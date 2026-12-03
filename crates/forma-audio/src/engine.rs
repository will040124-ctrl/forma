//! Two-thread engine: a decode thread owns the ring producer, an output thread
//! owns the consumer and is the only writer of the played-frame counter, so
//! position is derived from consumed samples rather than a wall clock.

use crate::decode::Decoder;
use crate::sink::{OutputMode, OutputPreferences, OutputRoute, Sink};
use crate::{AudioSpec, SharedRing};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

pub enum Command {
    Play(PathBuf),
    QueueNext(PathBuf),
    Pause,
    Resume,
    Seek(f64),
    Stop,
    Volume(f32),
}

#[derive(Clone, Debug)]
pub struct Snapshot {
    pub playing: bool,
    pub position: f64,
    pub duration: f64,
    pub spec: AudioSpec,
    pub mode: OutputMode,
    pub output_rate: u32,
    pub output_bits: u16,
    pub output_open: bool,
    pub output_error: Option<Arc<str>>,
    pub route: OutputRoute,
    pub resampled: bool,
    pub bit_perfect: bool,
    pub buffered: f32,
    pub underruns: u64,
    pub volume: f32,
    pub track: PathBuf,
    pub ended: bool,
}

struct State {
    spec: AudioSpec,
    duration: f64,
    mode: OutputMode,
    output_rate: u32,
    output_bits: u16,
    output_open: bool,
    output_error: Option<Arc<str>>,
    route: OutputRoute,
    resampled: bool,
    volume: f32,
    track: PathBuf,
    ended: bool,
}

struct Shared {
    ring: Arc<SharedRing>,
    playing: AtomicBool,
    frames: AtomicU64,
    /// Position requested by a seek/load; only the output thread copies this
    /// into `frames`, so the two writers can never race.
    seek_target: AtomicU64,
    generation: AtomicU64,
    underruns: AtomicU64,
    state: Mutex<State>,
    tap: Mutex<Vec<f32>>,
    want_spec: Mutex<Option<AudioSpec>>,
    output_config: Mutex<Option<OutputPreferences>>,
    decode_done: AtomicBool,
}

pub struct Engine {
    tx: mpsc::Sender<Command>,
    shared: Arc<Shared>,
}

const RING_CAP: usize = 48000 * 2; // ~0.5 s at 48 kHz stereo

impl Engine {
    /// The sink is constructed *on the output thread* (COM apartment affinity):
    /// pass a factory, e.g. `|| Box::new(WasapiSink::new())`.
    pub fn spawn(factory: impl FnOnce() -> Box<dyn Sink> + Send + 'static) -> Engine {
        let (tx, rx) = mpsc::channel::<Command>();
        let ring = SharedRing::new(RING_CAP);
        let shared = Arc::new(Shared {
            ring: ring.clone(),
            playing: AtomicBool::new(false),
            frames: AtomicU64::new(0),
            seek_target: AtomicU64::new(0),
            generation: AtomicU64::new(0),
            underruns: AtomicU64::new(0),
            state: Mutex::new(State {
                spec: AudioSpec { sample_rate: 44100, channels: 2, bit_depth: 16, codec: String::new() },
                duration: 0.0,
                mode: OutputMode::Shared,
                output_rate: 44100,
                output_bits: 32,
                output_open: false,
                output_error: None,
                route: OutputRoute::default(),
                resampled: false,
                volume: 1.0,
                track: PathBuf::new(),
                ended: false,
            }),
            tap: Mutex::new(Vec::new()),
            want_spec: Mutex::new(None),
            output_config: Mutex::new(None),
            decode_done: AtomicBool::new(false),
        });

        // Output thread: sole consumer, sole writer of the frame counter,
        // sole owner of the device sink.
        {
            let shared = shared.clone();
            let ring = ring.clone();
            std::thread::spawn(move || {
                #[cfg(windows)]
                let _pro_audio = crate::wasapi_sink::enter_pro_audio();
                let mut sink = factory();
                let mut opened: Option<AudioSpec> = None;
                let mut acc: u64 = 0;
                let mut seen: u64 = 0;
                // Source-timeline remainder when the sink resamples.
                let mut frac: f64 = 0.0;
                loop {
                    // Apply pending load/seek targets even while paused, so the
                    // progress bar follows a paused seek.
                    let g = shared.generation.load(Ordering::Relaxed);
                    if g != seen {
                        seen = g;
                        let target = shared.seek_target.load(Ordering::Relaxed);
                        acc = target;
                        shared.frames.store(target, Ordering::Relaxed);
                        frac = 0.0;
                    }
                    let preferences = shared.output_config.lock().unwrap().take();
                    if let Some(preferences) = preferences {
                        sink.close();
                        sink.configure(&preferences);
                        opened = None;
                        frac = 0.0;
                        let mut state = shared.state.lock().unwrap();
                        state.output_open = false;
                        state.output_error = None;
                        state.route = OutputRoute::default();
                    }
                    if !shared.playing.load(Ordering::Relaxed) {
                        std::thread::sleep(std::time::Duration::from_millis(5));
                        continue;
                    }
                    let want = shared.want_spec.lock().unwrap().clone();
                    if want != opened {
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
                                    state.output_error = None;
                                    opened = Some(spec);
                                }
                                Err(error) => {
                                    state.output_open = false;
                                    state.output_error = Some(error.into());
                                    shared.playing.store(false, Ordering::Relaxed);
                                    continue;
                                }
                            }
                        }
                    }
                    if opened.is_none() {
                        std::thread::sleep(Duration::from_millis(5));
                        continue;
                    }
                    let (rate, gain, resampled, out_rate) = {
                        let st = shared.state.lock().unwrap();
                        (
                            st.spec.sample_rate.max(8000),
                            st.volume,
                            st.resampled,
                            st.output_rate.max(8000),
                        )
                    };
                    let frames = (rate as usize / 100).max(64);
                    let got = sink.pump(&ring, frames, gain);
                    if let Some(error) = sink.take_error() {
                        sink.close();
                        opened = None;
                        let mut state = shared.state.lock().unwrap();
                        state.output_open = false;
                        state.output_error = Some(error.into());
                        shared.playing.store(false, Ordering::Relaxed);
                        continue;
                    }
                    if got == 0 {
                        shared.underruns.fetch_add(1, Ordering::Relaxed);
                        // End of playback = ring drained after decode finished,
                        // not end of decode (the ring may hold half a second).
                        if shared.decode_done.load(Ordering::Relaxed) && ring.len() == 0 {
                            shared.playing.store(false, Ordering::Relaxed);
                            shared.state.lock().unwrap().ended = true;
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
                    // advance; the next loop re-syncs from seek_target.
                    if shared.generation.load(Ordering::Relaxed) == g {
                        acc += advance;
                        shared.frames.store(acc, Ordering::Relaxed);
                    }
                }
            });
        }

        // Decode thread: sole producer.
        {
            let shared = shared.clone();
            std::thread::spawn(move || {
                let mut dec: Option<Decoder> = None;
                let mut next: Option<PathBuf> = None;
                let mut pending_seek: Option<f64> = None;
                loop {
                    while let Ok(cmd) = rx.try_recv() {
                        match cmd {
                            Command::Play(p) => {
                                dec = Decoder::open(&p).ok();
                                next = None;
                                pending_seek = None;
                                if let Some(d) = &dec {
                                    let mut st = shared.state.lock().unwrap();
                                    st.spec = d.spec().clone();
                                    st.duration = d.duration();
                                    st.track = p;
                                    st.ended = false;
                                    drop(st);
                                    *shared.want_spec.lock().unwrap() = Some(d.spec().clone());
                                }
                                shared.ring.clear();
                                shared.seek_target.store(0, Ordering::Relaxed);
                                shared.generation.fetch_add(1, Ordering::Relaxed);
                                shared.decode_done.store(false, Ordering::Relaxed);
                                shared.playing.store(true, Ordering::Relaxed);
                            }
                            Command::QueueNext(p) => next = Some(p),
                            Command::Pause => shared.playing.store(false, Ordering::Relaxed),
                            Command::Resume => shared.playing.store(true, Ordering::Relaxed),
                            Command::Seek(s) => pending_seek = Some(s),
                            Command::Stop => {
                                shared.playing.store(false, Ordering::Relaxed);
                                dec = None;
                                shared.ring.clear();
                            }
                            Command::Volume(v) => {
                                shared.state.lock().unwrap().volume = v.clamp(0.0, 1.0)
                            }
                        }
                    }
                    if let Some(s) = pending_seek.take() {
                        if let Some(d) = dec.as_mut() {
                            let _ = d.seek(s);
                        }
                        shared.ring.clear();
                        let rate = shared.state.lock().unwrap().spec.sample_rate as f64;
                        shared.seek_target.store((s * rate) as u64, Ordering::Relaxed);
                        shared.generation.fetch_add(1, Ordering::Relaxed);
                    }
                    let Some(d) = dec.as_mut() else {
                        std::thread::sleep(std::time::Duration::from_millis(5));
                        continue;
                    };
                    if shared.ring.len() > RING_CAP / 2 {
                        std::thread::sleep(std::time::Duration::from_millis(2));
                        continue;
                    }
                    let mut chunk = Vec::new();
                    match d.next_chunk(&mut chunk) {
                        Ok(false) => {
                            if let Ok(mut tap) = shared.tap.try_lock() {
                                let ch = d.spec().channels as usize;
                                tap.extend(chunk.chunks(ch).map(|f| f.iter().sum::<f32>() / ch as f32));
                                let excess = tap.len().saturating_sub(8192);
                                if excess > 0 {
                                    tap.drain(..excess);
                                }
                            }
                            shared.ring.push_blocking(&chunk);
                        }
                        Ok(true) => {
                            // Gapless: keep the stream and ring alive, swap decoder.
                            if let Some(p) = next.take() {
                                if let Ok(nd) = Decoder::open(&p) {
                                    let mut st = shared.state.lock().unwrap();
                                    st.spec = nd.spec().clone();
                                    st.duration = nd.duration();
                                    st.track = p;
                                    st.ended = false;
                                    drop(st);
                                    *shared.want_spec.lock().unwrap() = Some(nd.spec().clone());
                                    shared.decode_done.store(false, Ordering::Relaxed);
                                    shared.seek_target.store(0, Ordering::Relaxed);
                                    shared.generation.fetch_add(1, Ordering::Relaxed);
                                    dec = Some(nd);
                                }
                            } else {
                                // Keep playing until the ring drains.
                                shared.decode_done.store(true, Ordering::Relaxed);
                                dec = None;
                            }
                        }
                        Err(_) => {
                            dec = None;
                            shared.playing.store(false, Ordering::Relaxed);
                        }
                    }
                }
            });
        }

        Engine { tx, shared }
    }

    pub fn command(&self, c: Command) {
        let _ = self.tx.send(c);
    }

    pub fn configure_output(&self, preferences: OutputPreferences) {
        let mut pending = self.shared.output_config.lock().unwrap();
        *pending = Some(preferences);
        let mut state = self.shared.state.lock().unwrap();
        state.output_open = false;
        state.output_error = None;
        state.route = OutputRoute::default();
    }

    pub fn snapshot(&self) -> Snapshot {
        let st = self.shared.state.lock().unwrap();
        let frames = self.shared.frames.load(Ordering::Relaxed);
        let bit_perfect = st.output_open
            && st.spec.bit_depth <= 24
            && st.mode == OutputMode::Exclusive
            && !st.resampled
            && (st.volume - 1.0).abs() < 1e-6
            && st.output_bits >= st.spec.bit_depth;
        Snapshot {
            playing: self.shared.playing.load(Ordering::Relaxed),
            position: frames as f64 / st.spec.sample_rate.max(1) as f64,
            duration: st.duration,
            spec: st.spec.clone(),
            mode: st.mode,
            output_rate: st.output_rate,
            output_bits: st.output_bits,
            output_open: st.output_open,
            output_error: st.output_error.clone(),
            route: st.route.clone(),
            resampled: st.resampled,
            bit_perfect,
            buffered: self.shared.ring.len() as f32 / 2.0 / st.spec.sample_rate.max(1) as f32,
            underruns: self.shared.underruns.load(Ordering::Relaxed),
            volume: st.volume,
            track: st.track.clone(),
            ended: st.ended,
        }
    }

    pub fn tap_mono(&self, out: &mut Vec<f32>) {
        if let Ok(t) = self.shared.tap.try_lock() {
            out.clear();
            out.extend_from_slice(&t);
        }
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
}

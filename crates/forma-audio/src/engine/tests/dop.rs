use super::*;

const RATE: u32 = 176_400;

fn carrier() -> AudioSpec {
    AudioSpec { sample_rate: RATE, bit_depth: 24, channels: 2, codec: "DSD64".into() }
}

struct Device {
    clock: crate::NullSink,
    mode: OutputMode,
    info: OutputInfo,
    raw: bool,
    opens: Arc<Mutex<Vec<bool>>>,
    route_change: Arc<AtomicBool>,
    refuse: bool,
}

impl Device {
    fn new() -> Self {
        Self {
            clock: crate::NullSink::new(),
            mode: OutputMode::Exclusive,
            info: OutputInfo { out_rate: RATE, out_bits: 24, resampled: false },
            raw: false,
            opens: Arc::default(),
            route_change: Arc::default(),
            refuse: false,
        }
    }
}

impl Sink for Device {
    fn set_raw_passthrough(&mut self, raw: bool) { self.raw = raw; }
    fn configure(&mut self, prefs: &OutputPreferences) {
        self.mode = prefs.mode;
        self.refuse = false;
    }
    fn take_route_change(&mut self) -> bool {
        let changed = self.route_change.swap(false, Ordering::AcqRel);
        self.refuse |= changed;
        changed
    }
    fn open(&mut self, spec: &AudioSpec) -> Result<(), String> {
        self.opens.lock().unwrap().push(self.raw);
        if self.refuse {
            return Err(DOP_OUTPUT_ERROR.into());
        }
        self.clock.open(spec)
    }
    fn mode(&self) -> OutputMode { self.mode }
    fn info(&self) -> OutputInfo { self.info }
    fn route(&self) -> OutputRoute {
        OutputRoute {
            exclusive_error: self.refuse.then(|| "No compatible PCM format".into()),
            ..Default::default()
        }
    }
    fn close(&mut self) { self.clock.close(); }
    fn pump(&mut self, ring: &SharedRing, frames: usize, gain: f32) -> usize {
        self.clock.pump(ring, frames, gain)
    }
}

#[test]
fn strict_pcm_rejects_rate_or_precision_changes_without_enabling_raw_dop() {
    let mut device = Device::new();
    let request = OutputRequest { spec: carrier(), dop: false };
    for (mode, out_rate, out_bits, resampled, valid) in [
        (OutputMode::Exclusive, RATE, 24, false, true),
        (OutputMode::Exclusive, RATE, 32, false, true),
        (OutputMode::Shared, RATE, 32, false, false),
        (OutputMode::Exclusive, RATE, 16, false, false),
        (OutputMode::Exclusive, 48_000, 24, false, false),
        (OutputMode::Exclusive, RATE, 24, true, false),
    ] {
        device.mode = mode;
        device.info = OutputInfo { out_rate, out_bits, resampled };
        let result = request.open(&mut device, true);
        assert_eq!(result.is_ok(), valid, "{mode:?} {:?}", device.info);
        assert!(!device.raw);
        device.close();
        assert!(request.open(&mut device, false).is_ok());
        device.close();
    }
}

#[test]
fn negotiated_output_must_preserve_the_carrier() {
    let mut device = Device::new();
    let request = OutputRequest { spec: carrier(), dop: true };
    for (mode, out_rate, out_bits, resampled, valid) in [
        (OutputMode::Exclusive, RATE, 24, false, true),
        (OutputMode::Exclusive, RATE, 32, false, true),
        (OutputMode::Shared, RATE, 32, false, false),
        (OutputMode::Exclusive, RATE, 16, false, false),
        (OutputMode::Exclusive, 48_000, 24, false, false),
        (OutputMode::Exclusive, RATE, 24, true, false),
    ] {
        device.mode = mode;
        device.info = OutputInfo { out_rate, out_bits, resampled };
        let result = request.open(&mut device, false);
        assert_eq!(result.is_ok(), valid, "{mode:?} {:?}", device.info);
        device.close();
    }
}

// Feed a decoded buffer directly, bypassing the physical WASAPI capability probe.
// As in a normal load, wait for the previous generation's last pump to finish.
fn play_buffer(engine: &Engine, dop: bool) {
    let shared = &engine.shared;
    shared.playing.store(false, Ordering::Relaxed);
    let generation = {
        let mut state = shared.state.lock().unwrap();
        shared.request_output(&mut state, &carrier(), dop);
        reset_position(shared, 0, 0, true)
    };
    engine.output.unpark();
    wait_until("flush", || shared.output_generation.load(Ordering::Acquire) == generation);
    shared.ring.clear();
    shared.ring.push_blocking(&vec![0.0; RATE as usize * 2]);
    shared.decode_done.store(true, Ordering::Release);
    engine.command(Command::Resume);
}

fn assert_blocked(engine: &Engine) {
    wait_until("DoP safety stop", || {
        engine.snapshot().output_error.as_deref() == Some(DOP_OUTPUT_ERROR)
    });
    let snapshot = engine.snapshot();
    assert!(!snapshot.playing && !snapshot.output_open && !snapshot.output_reconnecting);
    assert!(!snapshot.dsd_dop && !snapshot.ended);
}

#[test]
fn same_spec_pcm_to_dop_checks_before_the_first_write_and_supports_retry() {
    let mut device = Device::new();
    device.mode = OutputMode::Shared;
    let opens = device.opens.clone();
    let engine = Engine::spawn(move || Box::new(device));
    play_buffer(&engine, false);
    wait_until("ordinary PCM", || engine.snapshot().position > 0.);
    play_buffer(&engine, true);
    assert_blocked(&engine);
    assert_eq!(engine.snapshot().position, 0.);
    assert_eq!(engine.shared.ring.len(), RATE as usize * 2);

    engine.configure_output(OutputPreferences { mode: OutputMode::Exclusive, ..Default::default() });
    engine.command(Command::Resume);
    wait_until("valid carrier", || engine.snapshot().position > 0.);
    assert!(engine.snapshot().dsd_dop);
    play_buffer(&engine, false);
    wait_until("back to PCM", || engine.snapshot().position > 0.);
    assert!(!engine.snapshot().dsd_dop);
    assert_eq!(*opens.lock().unwrap(), [false, true, true, false]);
}

#[test]
fn paused_pcm_replacement_clears_the_previous_carrier_failure() {
    let mut device = Device::new();
    device.refuse = true;
    let engine = Engine::spawn(move || Box::new(device));
    play_buffer(&engine, true);
    assert_blocked(&engine);
    assert!(engine.snapshot().route.exclusive_error.is_some());
    let path = fixture_named("pcm-after-dop.wav");
    engine.command(Command::LoadPaused { path: path.clone(), position: 0.0 });
    wait_until("paused PCM replacement", || engine.snapshot().track == path);
    let snapshot = engine.snapshot();
    assert!(!snapshot.playing && !snapshot.dsd_dop && snapshot.output_error.is_none());
    assert!(snapshot.route.exclusive_error.is_none());
}

#[test]
fn incompatible_default_change_pauses_instead_of_retrying_or_skipping() {
    let device = Device::new();
    let route_change = device.route_change.clone();
    let engine = Engine::spawn(move || Box::new(device));
    play_buffer(&engine, true);
    wait_until("DoP playback", || engine.snapshot().position > 0.);
    route_change.store(true, Ordering::Release);
    assert_blocked(&engine);
    let stopped_at = engine.snapshot().position;
    assert!(stopped_at > 0.);

    engine.configure_output(OutputPreferences { device_id: Some("DAC".into()), mode: OutputMode::Exclusive, ..Default::default() });
    engine.command(Command::Resume);
    wait_until("DoP resumed", || engine.snapshot().position > stopped_at);
    let snapshot = engine.snapshot();
    assert!(snapshot.dsd_dop && snapshot.output_error.is_none());
}

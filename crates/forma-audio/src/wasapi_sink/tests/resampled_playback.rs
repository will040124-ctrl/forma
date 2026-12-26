//! Drive the app-side filter offline. Only the opt-in silent probe opens a device.
use super::*;
use crate::{Command, Decoder, Engine, sink::OutputInfo};
use std::sync::{Arc, Mutex};

#[test]
fn sinc_budget_respects_endpoint_capacity_and_never_overwrites_padding() {
    assert_eq!(shared_period(44_100, Some(50_000)), 221);
    assert_eq!(shared_period(48_000, Some(100_000)), 480);
    assert_eq!(shared_period(96_000, None), 960);
    assert_eq!(shared_period(192_000, Some(-1)), 1920);
    let mut sink = WasapiSink::new();
    sink.period_frames = 480;
    sink.buffer_frames = 4800;
    assert_eq!(sink.write_budget(4800, 441), 441);
    sink.resampled = true;
    assert_eq!(sink.write_budget(4800, 441), 1440);
    assert_eq!(sink.write_budget(3840, 441), 480);
    assert_eq!(sink.write_budget(4320, 441), 960);
    assert_eq!(sink.write_budget(3360, 441), 0);
    assert_eq!(sink.write_budget(0, 441), 0);
    sink.buffer_frames = 720;
    assert_eq!(sink.write_budget(720, 441), 720);
    assert_eq!(sink.write_budget(113, 441), 113);
}

#[test]
fn sinc_keeps_up_with_endpoint_clock_and_recovers_a_delayed_wake() {
    for (src, dst) in [
        (44_100u32, 48_000u32),
        (44_100, 96_000),
        (48_000, 192_000),
        (48_000, 44_100),
        (192_000, 48_000),
    ] {
        let mut sink = WasapiSink::new();
        let period = (dst / 100) as usize;
        sink.resampled = true;
        sink.period_frames = period;
        sink.buffer_frames = 10 * period;
        let mut rs = StreamResampler::new(src, dst, 2).unwrap();
        rs.reserve_output(sink.sinc_lead());
        let capacity = rs.out_fifo.capacity();
        let mut input = vec![];
        let mut output = vec![];
        let samples: Vec<_> = (0..src)
            .flat_map(|n| {
                let a = (std::f64::consts::TAU * 997. * n as f64 / src as f64).sin() as f32;
                [a * 0.5, a * -0.25]
            })
            .collect();
        let ring = SharedRing::new(samples.len());
        ring.push_blocking(&samples);
        ring.set_final_frame(Some(src.into()));
        let mut actual = Vec::new();
        let mut queued = 0;
        let mut played = 0;
        let mut wake = 0;
        while played < dst as usize {
            let space = sink.buffer_frames - queued;
            let want = sink.write_budget(space, (src / 100) as usize);
            assert!(want <= space);
            let n = pull_resampled(&mut rs, &ring, &mut input, &mut output, want, 2);
            actual.extend_from_slice(&output[..n * 2]);
            queued += n;
            // Occasionally wait two periods between callbacks, including
            // one immediately after the initial packet primes the device.
            let elapsed = if wake % 17 == 0 { 2 * period } else { period };
            let need = elapsed.min(dst as usize - played);
            assert!(
                queued >= need,
                "{src} -> {dst} wake={wake} queued={queued} need={need}"
            );
            queued -= need;
            played += need;
            wake += 1;
        }
        assert_eq!(queued, 0);
        assert_eq!(actual.len(), dst as usize * 2);
        assert_eq!(
            rs.out_fifo.capacity(),
            capacity,
            "allocation while rendering"
        );
        assert!(rs.drained());
        // The scheduler must not conceal gaps by inserting zeroes or repeating samples.
        let mut reference = StreamResampler::new(src, dst, 2).unwrap();
        reference.push(&samples);
        reference.finish();
        let mut expected = vec![0.; actual.len()];
        assert_eq!(
            reference.take_into(dst as usize, &mut expected),
            dst as usize
        );
        assert!(
            expected.iter().eq(&actual),
            "discontinuous audio {src} -> {dst}"
        );
    }
}

#[test]
#[ignore = "brief all-zero shared playback on the default stereo float endpoint"]
fn silent_shared_sinc_keeps_device_padding() {
    let mut sink = WasapiSink::new();
    sink.configure(&crate::OutputPreferences {
        mode: OutputMode::Shared,
        app_resample: true,
        ..Default::default()
    });
    let mut spec = AudioSpec {
        sample_rate: 44_100,
        channels: 2,
        bit_depth: 16,
        codec: "silent probe".into(),
    };
    sink.open(&spec).unwrap();
    if sink.out_rate == spec.sample_rate && !sink.resampled {
        sink.close();
        spec.sample_rate = 32_000;
        sink.open(&spec).unwrap();
    }
    assert!(sink.resampled && sink.mode() == OutputMode::Shared);
    let client = sink.client.as_ref().unwrap();
    let capacity = client.get_buffer_size().unwrap();
    let hns = client.get_device_period().unwrap().0 as u64;
    let period = (hns * u64::from(sink.out_rate)).div_ceil(10_000_000) as u32;
    let seconds = std::env::var("FORMA_SINC_TEST_SECONDS")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(1)
        .clamp(1, 30);
    let samples = spec.sample_rate as usize * 2 * (2 * seconds + 2);
    let ring = SharedRing::new(samples);
    ring.push_blocking(&vec![0.0; samples]);
    // Deliberately pass the old, too-small hint. The endpoint has its own clock.
    let hint = spec.sample_rate as usize / 100;
    for pass in 0..2 {
        if pass == 1 {
            sink.flush().unwrap();
        }
        sink.set_paused(false).unwrap();
        let mut padding = Vec::new();
        let mut submitted = 0;
        let mut full_refills = 0;
        let started = Instant::now();
        while started.elapsed() < Duration::from_millis(seconds as u64 * 1_000 + 50) {
            let packet = sink.pump(&ring, hint, 0.);
            if submitted > 0 && packet == sink.sinc_lead() {
                full_refills += 1;
            }
            submitted += packet;
            assert!(sink.error.is_none(), "{:?}", sink.error);
            padding.push(sink.queued_frames().unwrap());
        }
        let elapsed = started.elapsed().as_secs_f64();
        let consumed = submitted - *padding.last().unwrap() as usize;
        let expected = elapsed * f64::from(sink.out_rate);
        padding.sort_unstable();
        let median = padding[padding.len() / 2];
        let p05 = padding[padding.len() / 20];
        println!(
            "{} -> {} Hz  pass={pass}  pumps={} capacity={capacity} period={period} submitted={submitted} elapsed={elapsed:.3}s padding p05={p05} median={median} full_refills={full_refills}",
            spec.sample_rate,
            sink.out_rate,
            padding.len()
        );
        assert!(median >= (period * 2).min(capacity).saturating_sub(1));
        assert!(p05 >= period.min(capacity).saturating_sub(1));
        assert!(consumed as f64 + 3. * f64::from(period) >= expected);
    }
    sink.close();
}

struct Capture {
    filter: StreamResampler,
    rendered: Arc<Mutex<Vec<f32>>>,
    input: Vec<f32>,
    block: Vec<f32>,
}

impl Sink for Capture {
    fn open(&mut self, spec: &AudioSpec) -> Result<(), String> {
        assert_eq!((spec.channels, spec.sample_rate), (2, 48_000));
        self.filter.reset();
        Ok(())
    }

    fn pump(&mut self, ring: &SharedRing, hint: usize, _: f32) -> usize {
        assert_eq!(hint, 441, "engine hints must use the output clock");
        let got = pull_resampled(
            &mut self.filter,
            ring,
            &mut self.input,
            &mut self.block,
            233,
            2,
        );
        self.rendered
            .lock()
            .unwrap()
            .extend_from_slice(&self.block[..got * 2]);
        std::thread::sleep(Duration::from_micros(400));
        got
    }

    fn is_drained(&self) -> bool {
        self.filter.drained()
    }
    fn mode(&self) -> OutputMode {
        OutputMode::Shared
    }
    fn info(&self) -> OutputInfo {
        OutputInfo {
            out_rate: 44_100,
            out_bits: 32,
            resampled: true,
        }
    }
    fn close(&mut self) {}
}

#[test]
fn sinc_seek_to_end_outputs_only_the_queued_track() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let first = fixtures.join("flac24.flac");
    let next = fixtures.join("alac24.m4a");
    let end = Decoder::open(&first).unwrap().duration();
    let mut decoder = Decoder::open(&next).unwrap();
    let mut samples = vec![];
    while !decoder.next_chunk(&mut samples).unwrap() {}
    let mut reference = StreamResampler::new(48_000, 44_100, 2).unwrap();
    reference.push(&samples);
    reference.finish();
    let mut expected = vec![0.; 2 * reference.output_frames()];
    reference.take_into(expected.len() / 2, &mut expected);

    let rendered = Arc::new(Mutex::new(vec![]));
    let sink = Capture {
        filter: StreamResampler::new(48_000, 44_100, 2).unwrap(),
        rendered: rendered.clone(),
        input: vec![],
        block: vec![],
    };
    let engine = Engine::spawn(move || Box::new(sink));
    engine.command(Command::LoadPaused { path: first, position: 0. });
    engine.command(Command::QueueNextTracked { path: next.clone(), origin: 8 });
    let seek = engine.seek(end);
    let start = Instant::now();
    while engine.snapshot().completed_seek < seek {
        assert!(start.elapsed() < Duration::from_secs(3), "seek was not acknowledged");
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(rendered.lock().unwrap().is_empty());
    engine.command(Command::Resume);
    loop {
        let s = engine.snapshot();
        assert!(s.playback_error.is_none(), "{s:?}");
        assert!(start.elapsed() < Duration::from_secs(4), "queue stalled: {s:?}");
        if s.ended {
            assert_eq!(s.track, next);
            assert_eq!(s.gapless_origin, Some(8));
            assert_eq!(s.underruns, 0);
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    let out = rendered.lock().unwrap();
    assert!(!expected.is_empty());
    assert_eq!(out.len(), expected.len());
    assert!(out.iter().eq(&expected), "extra or missing samples at the boundary");
}

#[test]
fn two_short_cue_tracks_use_one_filter_and_finish_at_the_last_source_frame() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/flac24.flac");
    let mut decoder = Decoder::open(&path).unwrap();
    let mut samples = vec![];
    while !decoder.next_chunk(&mut samples).unwrap() {}
    for (first, second) in [(1003, 17), (14400, 1), (14053, 8129), (19, 5)] {
        let end = first + second;
        let new_filter = || StreamResampler::new(48_000, 44_100, 2).unwrap();
        let mut reference = new_filter();
        reference.push(&samples[..end * 2]);
        reference.finish();
        let mut expected = vec![0.; 2 * reference.output_frames()];
        reference.take_into(expected.len() / 2, &mut expected);
        let rendered = Arc::new(Mutex::new(vec![]));
        let sink = Capture {
            filter: new_filter(),
            rendered: rendered.clone(),
            input: vec![],
            block: vec![],
        };
        let engine = Engine::spawn(move || Box::new(sink));
        let seconds = |n: usize| n as f64 / 48_000.;
        engine.command(Command::LoadRangePaused {
            path: path.clone(),
            start: 0.,
            end: Some(seconds(first)),
            position: 0.,
        });
        engine.command(Command::QueueLocal {
            path: path.clone(),
            origin: 7,
            start: Some(seconds(first)),
            end: Some(seconds(end)),
            gain: Default::default(),
        });
        engine.command(Command::Resume);
        let start = Instant::now();
        loop {
            let s = engine.snapshot();
            assert!(
                start.elapsed() < Duration::from_secs(3),
                "stuck on {first} + {second}: {s:?}"
            );
            if s.ended {
                assert_eq!(s.gapless_origin, Some(7));
                assert_eq!(
                    (s.position * 48_000.).round() as usize,
                    second,
                    "{first} + {second}"
                );
                assert_eq!(s.underruns, 0);
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        let out = rendered.lock().unwrap();
        assert_eq!(out.len(), expected.len());
        assert!(
            out.iter().eq(&expected),
            "different signal for {first} + {second}"
        );
    }
}

fn tone_gain_db(src: u32, dst: u32, frequency: f64) -> f64 {
    let mut rs = StreamResampler::new(src, dst, 1).unwrap();
    let samples = (0..src / 2)
        .map(|i| (0.5 * (std::f64::consts::TAU * frequency * i as f64 / src as f64).sin()) as f32)
        .collect::<Vec<_>>();
    rs.push(&samples);
    rs.finish();
    let mut out = vec![0.; rs.output_frames()];
    rs.take_into(out.len(), &mut out);
    assert_eq!(out.len(), (dst / 2) as usize);
    // 300 ms at integer numbers of cycles, away from filter transients.
    let stable = &out[dst as usize / 10..dst as usize * 4 / 10];
    let power = stable.iter().map(|&s| f64::from(s).powi(2)).sum::<f64>() / stable.len() as f64;
    10. * (power / 0.125).log10()
}

#[test]
fn music_band_stays_flat_and_above_nyquist_signals_are_suppressed() {
    for (src, dst) in [
        (44_100, 48_000),
        (48_000, 44_100),
        (96_000, 44_100),
        (192_000, 44_100),
    ] {
        let gains = [50., 1000., 10000., 18000., 20000.].map(|hz| tone_gain_db(src, dst, hz));
        let stop = (src > dst).then(|| tone_gain_db(src, dst, 23_000.));
        println!("{src} to {dst} Hz, passband {gains:.5?} dB, 23 kHz {stop:.2?} dB");
        assert!(gains.iter().all(|gain| gain.abs() < 0.1));
        assert!(stop.is_none_or(|gain| gain < -80.));
    }
}

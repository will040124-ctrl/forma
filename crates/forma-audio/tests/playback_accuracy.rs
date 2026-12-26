//! Compare the actual interleaved PCM handed to the sink with a continuous
//! decode. A plausible duration or UI position alone cannot catch a packet
//! that starts before a CUE boundary.
use forma_audio::{
    AudioSpec, Command, Decoder, Engine, OutputMode, SharedRing, Sink, sink::OutputInfo,
};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

fn fixture(file: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(file)
}

fn decode_all(d: &mut Decoder) -> Vec<f32> {
    let mut samples = Vec::new();
    while !d.next_chunk(&mut samples).unwrap() {}
    samples
}

fn assert_pcm(actual: &[f32], expected: &[f32]) {
    assert_eq!(actual.len() / 2, expected.len() / 2, "frame count");
    if let Some(i) = actual.iter().zip(expected).position(|(a, b)| a != b) {
        panic!(
            "frame {}, channel {}: {} != {}",
            i / 2,
            i % 2,
            actual[i],
            expected[i]
        );
    }
}

#[test]
fn flac_seek_matches_continuous_pcm_at_packet_and_file_edges() {
    let mut d = Decoder::open(&fixture("flac24.flac")).unwrap();
    let original = decode_all(&mut d);
    assert_eq!(original.len(), 2 * 144_000);
    for frame in [59_232, 1, 55_295, 55_296, 55_297, 143_999, 0, 59_232] {
        let target = frame as f64 / 48_000.;
        let reached = d.seek_position(target).unwrap();
        assert!(
            (reached - target).abs() < 0.5 / 48_000.,
            "{reached} != {target}"
        );
        assert_pcm(&decode_all(&mut d), &original[2 * frame..]);
    }
}

#[test]
fn seeking_to_the_end_is_silent_and_reversible() {
    for file in ["flac24.flac", "alac24.m4a"] {
        let mut d = Decoder::open(&fixture(file)).unwrap();
        let expected = decode_all(&mut d);
        let end = d.duration();
        assert!(end > 0.);
        for request in [end, end + 1., end] {
            d.seek(0.).unwrap();
            assert!(!d.next_chunk(&mut Vec::new()).unwrap());
            assert_eq!(d.seek_position(request).unwrap(), end, "{file}");
            let mut tail = Vec::new();
            assert!(d.next_chunk(&mut tail).unwrap());
            assert!(d.next_chunk(&mut tail).unwrap());
            assert!(tail.is_empty());
            d.seek(0.).unwrap();
            assert_pcm(&decode_all(&mut d), &expected);
        }
    }
}

#[derive(Default, Clone)]
struct Capture(Arc<Mutex<Vec<f32>>>);

impl Sink for Capture {
    fn open(&mut self, spec: &AudioSpec) -> Result<(), String> {
        assert_eq!((spec.sample_rate, spec.channels), (48_000, 2));
        Ok(())
    }
    fn pump(&mut self, ring: &SharedRing, frames: usize, _gain: f32) -> usize {
        let mut chunk = vec![0.; frames * 2];
        let samples = ring.pop_try(&mut chunk);
        self.0.lock().unwrap().extend_from_slice(&chunk[..samples]);
        std::thread::sleep(Duration::from_micros(200));
        samples / 2
    }
    fn mode(&self) -> OutputMode {
        OutputMode::Shared
    }
    fn info(&self) -> OutputInfo {
        OutputInfo {
            out_rate: 48_000,
            out_bits: 32,
            resampled: false,
        }
    }
    fn close(&mut self) {}
}

fn wait_for(engine: &Engine, test: impl Fn(&forma_audio::Snapshot) -> bool) {
    let start = Instant::now();
    loop {
        let snapshot = engine.snapshot();
        if test(&snapshot) {
            return;
        }
        assert!(start.elapsed() < Duration::from_secs(5), "{snapshot:?}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn seeking_to_the_end_reports_completion_without_a_decode_error() {
    let engine = Engine::spawn(|| Box::new(forma_audio::NullSink::new()));
    engine.command(Command::Play(fixture("flac24.flac")));
    wait_for(&engine, |s| s.playing && s.position > 0.);
    let end = engine.snapshot().duration;
    let seek = engine.seek(end);
    wait_for(&engine, |s| s.completed_seek >= seek && (s.ended || s.playback_error.is_some()));
    let s = engine.snapshot();
    assert!(s.playback_error.is_none(), "{s:?}");
    assert!(s.ended && !s.playing);
    assert!((s.position - end).abs() < 0.5 / 48_000.);
}

#[test]
fn seeking_to_the_end_while_paused_allows_dragging_back_and_resuming() {
    let engine = Engine::spawn(|| Box::new(forma_audio::NullSink::new()));
    engine.command(Command::Play(fixture("flac24.flac")));
    wait_for(&engine, |s| s.playing && s.position > 0.);
    engine.command(Command::Pause);
    wait_for(&engine, |s| !s.playing);
    let end = engine.snapshot().duration;
    for position in [end, 0.25, end + 0.0001, 0.75] {
        let seek = engine.seek(position);
        wait_for(&engine, |s| s.completed_seek >= seek);
        let s = engine.snapshot();
        assert!(s.playback_error.is_none() && !s.playing, "{s:?}");
        assert!((s.position - position.min(end)).abs() < 0.5 / 48_000.);
    }
    engine.command(Command::Resume);
    wait_for(&engine, |s| s.playing && s.position > 0.76);
    assert!(engine.snapshot().playback_error.is_none());
}

fn play_slice(
    cmd: Command,
    paused: Option<f64>,
    seek: Option<f64>,
    samples: std::ops::Range<usize>,
) {
    let original = decode_all(&mut Decoder::open(&fixture("flac24.flac")).unwrap());
    let captured = Capture::default();
    let output = captured.clone();
    let engine = Engine::spawn(move || Box::new(output));
    engine.command(cmd);
    if let Some(position) = paused {
        wait_for(&engine, |s| s.duration > 0. && !s.playing);
        assert!((engine.snapshot().position - position).abs() < 0.5 / 48_000.);
        if let Some(target) = seek {
            let id = engine.seek(target);
            wait_for(&engine, |s| s.completed_seek >= id);
            let s = engine.snapshot();
            assert!(!s.playing);
            assert!((s.position - target).abs() < 0.5 / 48_000., "{s:?}");
        }
        assert!(captured.0.lock().unwrap().is_empty());
        engine.command(Command::Resume);
    }
    wait_for(&engine, |s| s.ended);
    assert_pcm(
        &captured.0.lock().unwrap(),
        &original[samples.start * 2..samples.end * 2],
    );
}

#[test]
fn range_starts_in_packet_and_ends_at_exact_frame() {
    let path = fixture("flac24.flac");
    play_slice(
        Command::PlayRange {
            path,
            start: 1.24,
            end: Some(2.24),
        },
        None,
        None,
        59_520..107_520,
    );
}

#[test]
fn short_resume_offset_is_preserved() {
    let path = fixture("flac24.flac");
    play_slice(
        Command::LoadPaused {
            path,
            position: 0.234,
        },
        Some(0.234),
        None,
        11_232..144_000,
    );
}

#[test]
fn paused_seek_resumes_at_the_requested_frame() {
    let path = fixture("flac24.flac");
    play_slice(
        Command::LoadPaused { path, position: 0. },
        Some(0.),
        Some(1.234),
        59_232..144_000,
    );
}

#[test]
fn cue_resume_and_seek_use_track_relative_positions() {
    let path = fixture("flac24.flac");
    play_slice(
        Command::LoadRangePaused {
            path,
            start: 1.24,
            end: Some(2.24),
            position: 0.404,
        },
        Some(0.404),
        Some(0.001),
        59_568..107_520,
    );
}

#[test]
fn alac_reports_source_precision_and_preserves_frames() {
    let path = fixture("alac24.m4a");
    assert_eq!(forma_audio::probe(&path).unwrap().spec.bit_depth, 24);
    let mut d = Decoder::open(&path).unwrap();
    assert_eq!(d.spec().bit_depth, 24);
    let original = decode_all(&mut d);
    d.seek(0.05).unwrap();
    assert_pcm(&decode_all(&mut d), &original[4800..]);
}

#[test]
fn opus_decodes_with_encoder_delay_and_final_padding_removed() {
    let path = fixture("opus.opus");
    let mut d = Decoder::open(&path).unwrap();
    assert_eq!(d.spec().codec, "OPUS");
    assert_eq!(d.spec().bit_depth, 0);
    let samples = decode_all(&mut d);
    assert_eq!(samples.len(), 2 * 144_000);
    assert!((d.duration() - 3.).abs() < 0.5 / 48_000.);
    assert!(samples.iter().all(|s| s.is_finite()));
    assert!(samples.iter().any(|s| s.abs() > 0.2));
    d.seek(0.).unwrap();
    assert_pcm(&decode_all(&mut d), &samples);
    for frame in [59_232, 1, 143_999, 47_999] {
        d.seek(frame as f64 / 48_000.).unwrap();
        let rest = decode_all(&mut d);
        assert_eq!(rest.len(), 2 * (144_000 - frame));
        let rms = (rest
            .iter()
            .zip(&samples[2 * frame..])
            .map(|(a, b)| (a - b).powi(2))
            .sum::<f32>()
            / rest.len() as f32)
            .sqrt();
        assert!(rms < 0.015, "Opus seek frame {frame}, RMS difference {rms}");
    }
}

#[test]
fn aiff_is_decoded_as_big_endian_pcm() {
    let mut d = Decoder::open(&fixture("pulse.aiff")).unwrap();
    assert_eq!((d.spec().bit_depth, d.spec().sample_rate), (16, 48_000));
    let samples = decode_all(&mut d);
    assert_eq!(samples.len(), 2 * 5760);
    assert!(samples.iter().all(|s| s.abs() < 0.251));
}

fn lossy_seek(file: &str) {
    let path = fixture(file);
    let mut d = Decoder::open(&path).unwrap();
    let original = decode_all(&mut d);
    assert_eq!(original.len(), 2 * 144_000);
    assert!((forma_audio::probe(&path).unwrap().duration - 3.).abs() < 1e-6);
    for frame in [59_232, 1, 84_932, 143_999, 0] {
        d.seek(frame as f64 / 48_000.).unwrap();
        let rest = decode_all(&mut d);
        let reference = &original[2 * frame..];
        assert_eq!(rest.len(), reference.len(), "{file} from {frame}");
        let peak = rest
            .iter()
            .zip(reference)
            .map(|(a, b)| (a - b).abs())
            .fold(0_f32, f32::max);
        assert!(peak < 0.015, "{file} from {frame}, max difference {peak}");
    }
}

#[test]
fn mp4_aac_uses_the_track_edit_and_discards_padding() {
    lossy_seek("aac.m4a");
}

#[test]
fn mp3_seek_primes_the_bit_reservoir() {
    lossy_seek("cbr.mp3");
}

#[test]
fn vorbis_seek_primes_the_overlap_window() {
    lossy_seek("vorbis.ogg");
}

#[test]
fn gapless_metadata_waits_for_the_output_boundary() {
    let path = fixture("flac24.flac");
    let next = fixture("alac24.m4a");
    let engine = Engine::spawn(|| Box::new(forma_audio::NullSink::new()));
    engine.command(Command::LoadRangePaused {
        path: path.clone(),
        start: 0.25,
        end: Some(0.556),
        position: 0.,
    });
    engine.command(Command::QueueNextTracked {
        path: next.clone(),
        origin: 4,
    });
    engine.command(Command::Resume);
    wait_for(&engine, |s| s.position >= 0.03);
    let s = engine.snapshot();
    assert_eq!(s.track, path);
    assert!(s.gapless_origin.is_none());
    assert!((s.duration - 0.306).abs() < 1e-6);
    assert!(s.buffered > 0.28, "successor was not prefetched");
    wait_for(&engine, |s| s.track == next);
    let s = engine.snapshot();
    assert_eq!(s.gapless_origin, Some(4));
    assert!(s.position < 0.06, "wrong offset at boundary {s:?}");
    wait_for(&engine, |s| s.ended);
    assert!((engine.snapshot().position - 0.12).abs() < 1e-6);
}

#[test]
fn clearing_a_prefetched_track_removes_only_unplayed_successor_pcm() {
    let path = fixture("flac24.flac");
    let engine = Engine::spawn(|| Box::new(forma_audio::NullSink::new()));
    engine.command(Command::LoadRangePaused {
        path: path.clone(),
        start: 0.,
        end: Some(0.3),
        position: 0.,
    });
    engine.command(Command::QueueNext(fixture("alac24.m4a")));
    engine.command(Command::Resume);
    wait_for(&engine, |s| s.position > 0.02 && s.buffered > 0.31);
    engine.command(Command::ClearNext);
    wait_for(&engine, |s| s.ended);
    let s = engine.snapshot();
    assert_eq!(s.track, path);
    assert!((s.position - 0.3).abs() < 1e-6);
}

#[test]
fn pause_and_seek_near_the_end_keep_the_decoder_alive() {
    let path = fixture("flac24.flac");
    let engine = Engine::spawn(|| Box::new(forma_audio::NullSink::new()));
    engine.command(Command::PlayRange {
        path,
        start: 0.,
        end: Some(0.35),
    });
    wait_for(&engine, |s| s.position >= 0.04);
    engine.command(Command::Pause);
    let seek = engine.seek(0.2);
    wait_for(&engine, |s| s.completed_seek >= seek);
    let s = engine.snapshot();
    assert!(!s.playing);
    assert!((s.position - 0.2).abs() < 1e-6);
    engine.command(Command::Resume);
    wait_for(&engine, |s| s.ended);
    assert!((engine.snapshot().position - 0.35).abs() < 1e-6);
}

#[test]
fn device_padding_delays_the_playhead_and_does_not_count_as_starvation() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    struct Delayed(Arc<AtomicUsize>);
    impl Sink for Delayed {
        fn open(&mut self, _: &AudioSpec) -> Result<(), String> {
            Ok(())
        }
        fn mode(&self) -> OutputMode {
            OutputMode::Shared
        }
        fn info(&self) -> OutputInfo {
            OutputInfo {
                out_rate: 48_000,
                out_bits: 32,
                resampled: false,
            }
        }
        fn close(&mut self) {}
        fn pump(&mut self, ring: &SharedRing, frames: usize, _: f32) -> usize {
            if self.0.fetch_add(1, Ordering::AcqRel) > 0 {
                std::thread::sleep(Duration::from_millis(3));
                return 0; // device full, the entire first period is still queued
            }
            ring.pop_try(&mut vec![0.; 2 * frames]) / 2
        }
        fn queued_frames(&self) -> Option<u32> {
            Some(480)
        }
        fn is_drained(&self) -> bool {
            false
        }
    }
    let calls = Arc::new(AtomicUsize::new(0));
    let pump_calls = calls.clone();
    let engine = Engine::spawn(move || Box::new(Delayed(pump_calls)));
    engine.command(Command::Play(fixture("flac24.flac")));
    wait_for(&engine, |_| calls.load(Ordering::Acquire) >= 4);
    let s = engine.snapshot();
    assert!(s.output_open && s.playing && s.buffered > 0.);
    assert_eq!(s.position, 0.);
    assert_eq!(s.underruns, 0);
}

#[test]
fn strict_exclusive_refuses_shared_before_writing_and_allows_an_explicit_retry() {
    let sink = forma_audio::NullSink::new();
    let written = sink.written.clone();
    let engine = Engine::spawn(move || Box::new(sink));
    let preferences = forma_audio::OutputPreferences {
        mode: OutputMode::Exclusive,
        strict_exclusive: true,
        ..Default::default()
    };
    engine.configure_output(preferences);
    engine.command(Command::Volume(0.17));
    engine.command(Command::LoadPaused {
        path: fixture("flac24.flac"),
        position: 1.234,
    });
    engine.command(Command::Resume);
    wait_for(&engine, |s| s.output_error.is_some() || s.position > 1.24);
    let stopped = engine.snapshot();
    assert_eq!(
        stopped.output_error.as_deref(),
        Some(forma_audio::sink::STRICT_OUTPUT_ERROR)
    );
    assert!(!stopped.output_open && !stopped.playing && !stopped.ended);
    assert_eq!(written.load(std::sync::atomic::Ordering::Acquire), 0);
    assert_eq!(stopped.position, 1.234);
    assert_eq!(stopped.volume, 0.17);
    engine.configure_output(Default::default());
    assert!(!engine.snapshot().playing);
    engine.command(Command::Resume);
    wait_for(&engine, |s| s.position > 1.24);
    let shared = engine.snapshot();
    assert_eq!(shared.mode, OutputMode::Shared);
    assert!(shared.output_error.is_none() && shared.playing);
    assert_eq!(shared.volume, 0.17);
}

#[test]
fn failed_local_open_does_not_leave_the_previous_song_active() {
    let engine = Engine::spawn(|| Box::new(forma_audio::NullSink::new()));
    engine.command(Command::Play(fixture("flac24.flac")));
    wait_for(&engine, |s| s.position > 0.);
    let missing = fixture("unavailable-file.flac");
    engine.command(Command::Play(missing.clone()));
    wait_for(&engine, |s| !s.playing);
    let failed = engine.snapshot();
    assert_eq!(failed.track, missing);
    assert!(!failed.ended && failed.duration == 0.);
    assert!(failed.spec.codec.is_empty());
    engine.command(Command::Play(fixture("alac24.m4a")));
    wait_for(&engine, |s| s.ended);
    let s = engine.snapshot();
    assert_eq!(s.track, fixture("alac24.m4a"));
}

#[test]
fn incomplete_pcm_and_flac_are_not_successful_end_of_track() {
    let root = tempfile::tempdir().unwrap();
    let wav = root.path().join("torn.wav");
    forma_audio::decode::tests_support::write_wav(&wav, 48000, 3.);
    let flac = root.path().join("torn.flac");
    std::fs::copy(fixture("flac24.flac"), &flac).unwrap();
    for path in [wav, flac] {
        let f = std::fs::File::options().write(true).open(&path).unwrap();
        f.set_len(f.metadata().unwrap().len() / 2).unwrap();
        drop(f);
        let mut d = Decoder::open(&path).unwrap();
        let mut pcm = Vec::new();
        let result = loop {
            match d.next_chunk(&mut pcm) {
                Ok(false) => continue,
                result => break result,
            }
        };
        assert!(!pcm.is_empty() && pcm.len() < 3 * 48000 * 2);
        assert!(result.is_err(), "premature EOF accepted for {path:?}");
        let engine = Engine::spawn(|| Box::new(Capture(Default::default())));
        engine.command(Command::Play(path.clone()));
        wait_for(&engine, |s| s.playback_error.is_some() || s.ended);
        let failed = engine.snapshot();
        assert!(!failed.ended && !failed.playing && failed.position < failed.duration);
        assert!(failed.playback_error.as_deref().unwrap().contains("完整"));
        engine.command(Command::Play(fixture("flac24.flac")));
        wait_for(&engine, |s| s.ended && s.playback_error.is_none());
    }
}

#[test]
fn floating_pcm_cannot_pass_non_finite_values_to_the_sink() {
    let root = tempfile::tempdir().unwrap();
    let wav = root.path().join("float.wav");
    forma_audio::decode::tests_support::write_wav(&wav, 48000, 0.25);
    let mut bytes = std::fs::read(&wav).unwrap();
    bytes[20..22].copy_from_slice(&3_u16.to_le_bytes());
    bytes[28..32].copy_from_slice(&(48000_u32 * 8).to_le_bytes());
    bytes[32..34].copy_from_slice(&8_u16.to_le_bytes());
    bytes[34..36].copy_from_slice(&32_u16.to_le_bytes());
    bytes[44..].fill(0);
    bytes[52..56].copy_from_slice(&f32::NAN.to_le_bytes());
    std::fs::write(&wav, bytes).unwrap();
    let mut d = Decoder::open(&wav).unwrap();
    let mut pcm = Vec::new();
    assert_eq!(d.spec().bit_depth, 32);
    assert!(d.next_chunk(&mut pcm).is_err());
    assert!(pcm.is_empty());
}

#[test]
fn unknown_and_companded_formats_are_not_advertised_as_lossless() {
    let spec = forma_audio::probe(&fixture("flac24.flac")).unwrap().spec;
    for codec in ["FLAC", "alac", "PCM_S24LE", "PCM_U8", "PCM_F32BE", "DSD128"] {
        assert!(AudioSpec { codec: codec.into(), ..spec.clone() }.is_lossless(), "{codec}");
    }
    for codec in ["PCM_ALAW", "PCM_MULAW", "OPUS", "AAC", "PCM_FOO", "unknown", ""] {
        assert!(!AudioSpec { codec: codec.into(), ..spec.clone() }.is_lossless(), "{codec}");
    }
}

#[test]
fn live_preamp_and_bypass_do_not_step_or_drop_frames_at_the_sink() {
    let root = tempfile::tempdir().unwrap();
    let wav = root.path().join("level.wav");
    forma_audio::decode::tests_support::write_wav(&wav, 48000, 5.);
    let mut bytes = std::fs::read(&wav).unwrap();
    for sample in bytes[44..].chunks_exact_mut(2) {
        sample.copy_from_slice(&8192_i16.to_le_bytes());
    }
    std::fs::write(&wav, bytes).unwrap();
    let captured = Arc::new(Mutex::new(Vec::<f32>::new()));
    let writer = captured.clone();
    let engine = Engine::spawn(move || Box::new(Capture(writer)));
    engine.command(Command::Play(wav));
    wait_for(&engine, |s| s.position > 0.02);
    let mut dsp = forma_audio::DspConfig::preset_flat();
    dsp.peq_enabled = true;
    dsp.preamp_db = -12.;
    engine.command(Command::SetDsp(dsp));
    wait_for(&engine, |s| s.dsp_active && captured.lock().unwrap().last().is_some_and(|v| *v < 0.064));
    engine.command(Command::SetDsp(forma_audio::DspConfig::preset_flat()));
    wait_for(&engine, |s| s.ended);
    let pcm = captured.lock().unwrap();
    assert_eq!(pcm.len(), 5 * 48_000 * 2);
    assert_eq!(pcm[0], 0.25);
    assert_eq!(pcm.last(), Some(&0.25));
    assert!(pcm.windows(2).all(|w| (w[0] - w[1]).abs() < 0.001));
}

/// A real device may still hold the last successful write when it vanishes,
/// and the failed write has already read another whole packet from the ring.
struct Disconnected {
    output: Capture,
    writes: usize,
    queued: u32,
    failed: bool,
    change_default: bool,
}

impl Sink for Disconnected {
    fn open(&mut self, spec: &AudioSpec) -> Result<(), String> {
        self.output.open(spec)
    }
    fn mode(&self) -> OutputMode { self.output.mode() }
    fn info(&self) -> OutputInfo { self.output.info() }
    fn close(&mut self) { self.queued = 0; }
    fn can_reconnect(&self) -> bool { true }
    fn queued_frames(&self) -> Option<u32> { Some(self.queued) }
    fn take_error(&mut self) -> Option<String> {
        std::mem::take(&mut self.failed).then(|| "device removed".to_owned())
    }
    fn take_route_change(&mut self) -> bool {
        if self.writes == 3 && self.change_default {
            self.writes = 4;
            return true;
        }
        false
    }
    fn pump(&mut self, ring: &SharedRing, frames: usize, gain: f32) -> usize {
        if self.writes == 2 || self.writes == 3 {
            let mut packet = vec![0.; frames * 2];
            let frames = ring.pop_try(&mut packet) / 2;
            if frames == 0 { return 0; }
            self.writes += 1;
            if self.writes == 3 {
                self.queued = frames as u32;
                return frames;
            }
            self.failed = true;
            return 0;
        }
        let written = self.output.pump(ring, frames, gain);
        self.writes += usize::from(written != 0);
        written
    }
}

fn check_device_interruption(fixed: bool, change_default: bool) {
    let captured = Arc::new(Mutex::new(Vec::<f32>::new()));
    let output = Capture(captured.clone());
    let engine = Engine::spawn(move || Box::new(Disconnected {
        output, writes: 0, queued: 0, failed: false, change_default,
    }));
    if fixed {
        engine.configure_output(forma_audio::OutputPreferences {
            device_id: Some("headphones".into()), ..Default::default()
        });
    }
    let path = fixture("flac24.flac");
    let source = decode_all(&mut Decoder::open(&path).unwrap());
    engine.command(Command::Volume(0.27));
    engine.command(Command::Play(path));
    if fixed {
        wait_for(&engine, |s| s.output_error.is_some() || s.ended);
        let s = engine.snapshot();
        assert!(!s.playing && !s.ended && !s.output_reconnecting, "{s:?}");
        assert_eq!(s.position, 0.02);
        assert_eq!(s.volume, 0.27);
        assert_eq!(captured.lock().unwrap().len(), 2 * 960);
        engine.command(Command::Resume);
    }
    wait_for(&engine, |s| s.ended);
    let s = engine.snapshot();
    assert!(s.output_error.is_none() && !s.output_reconnecting);
    assert_eq!(s.volume, 0.27);
    assert_pcm(&captured.lock().unwrap(), &source);
}

#[test]
fn fixed_device_loss_stays_paused_until_retry_and_restores_unheard_frames() {
    check_device_interruption(true, false);
}

#[test]
fn default_device_reconnect_replays_only_unheard_frames() {
    check_device_interruption(false, false);
}

#[test]
fn default_device_notification_keeps_unheard_padding() {
    check_device_interruption(false, true);
}

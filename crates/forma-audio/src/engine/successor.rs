//! Prepare the head of a gapless local track without publishing a new
//! playhead. The old decoder remains available for a seek until handoff.
use super::*;

#[derive(Clone, Debug, PartialEq)]
pub(super) struct NextTrack {
    pub path: PathBuf,
    pub origin: Option<u64>,
    pub gain: TrackReplayGain,
    pub start: Option<f64>,
    pub end: Option<f64>,
}

pub(super) struct Successor {
    pub item: NextTrack,
    pub decoder: Decoder,
    /// Absolute frame in the current output generation.
    pub boundary: u64,
    pub prefix: Vec<f32>,
    pub written: usize,
    pub complete: bool,
    pub dsp: Option<DspProcessor>,
    summary: String,
}

impl Successor {
    pub fn open(item: NextTrack, boundary: u64) -> Option<Self> {
        let mut decoder = Decoder::open(&item.path).ok()?;
        if let Some(start) = item.start {
            if !start.is_finite()
                || start < 0.
                || item.end.is_some_and(|end| !end.is_finite() || end <= start)
            {
                return None;
            }
            if start > 0. {
                decoder.seek(start).ok()?;
            }
        }
        Some(Self {
            item,
            decoder,
            boundary,
            prefix: Vec::new(),
            written: 0,
            complete: false,
            dsp: None,
            summary: String::new(),
        })
    }

    pub fn prepare(&mut self, shared: &Shared) -> bool {
        let spec = self.decoder.spec();
        let rate = spec.sample_rate;
        let channels = spec.channels;
        let available = self
            .item
            .end
            .map(|end| {
                let frames = ((end - self.item.start.unwrap_or(0.)) * f64::from(rate)).round();
                (frames as usize).saturating_mul(channels as usize)
            })
            .unwrap_or(usize::MAX);
        let limit = (rate as usize / 6 * channels as usize)
            .min(RING_CAP / 4)
            .min(available);
        let source = shared.source.load(Ordering::Acquire);
        while self.prefix.len() < limit {
            if shared.shutdown.load(Ordering::Acquire)
                || shared.source.load(Ordering::Acquire) != source
            {
                return false;
            }
            match self.decoder.next_chunk(&mut self.prefix) {
                Ok(true) => {
                    self.complete = true;
                    break;
                }
                Ok(false) => {}
                Err(_) => return false,
            }
        }
        if self.prefix.is_empty() {
            return false;
        }
        self.complete |= self.prefix.len() >= available;
        self.prefix.truncate(available);
        let config = shared.dsp.lock().unwrap().0.clone();
        let mut dsp = DspProcessor::new(&config, self.item.gain, rate, channels);
        dsp.process_interleaved(&mut self.prefix);
        self.dsp = Some(dsp);
        self.summary = config.summary(self.item.gain);
        true
    }

    pub fn feed(&mut self, shared: &Shared) -> bool {
        let ch = usize::from(self.decoder.spec().channels.max(1));
        while self.written < self.prefix.len() {
            let n = shared.ring.push_available(&self.prefix[self.written..], ch);
            if n == 0 {
                return false;
            }
            self.written += n;
        }
        true
    }

    /// Same-format playback retains a single, continuous device counter.
    /// Only a different output format needs a new counter and output request.
    pub fn present(&self, shared: &Shared, same_format: bool) {
        let mut dsp = shared.dsp.lock().unwrap();
        dsp.1 = self.item.gain;
        let mut state = shared.state.lock().unwrap();
        if same_format {
            state.frame_origin = self.boundary;
            state.spec = self.decoder.spec().clone();
            state.dsp_active = self.dsp.as_ref().is_some_and(DspProcessor::is_active);
            state.dsp_summary.clone_from(&self.summary);
        } else {
            state.frame_origin = 0;
            shared.ring.set_final_frame(None);
            shared.request_output(&mut state, self.decoder.spec(), self.decoder.is_dop());
            state.dsp_active = dsp.0.is_active(self.item.gain);
            state.dsp_summary = dsp.0.summary(self.item.gain);
            reset_position(shared, 0, 0, false);
        }
        state.exact_pcm = self.decoder.exact_pcm();
        state.duration = (self.item.end.unwrap_or(self.decoder.duration())
            - self.item.start.unwrap_or(0.))
        .max(0.);
        state.track.clone_from(&self.item.path);
        state.gapless_origin = self.item.origin;
        state.gapless_start = self.item.start;
        state.comparison_gain_db = None;
        state.section = None;
        state.ended = false;
        state.playback_error = None;
        state.stream_ready = None;
        state.stream_wait = None;
        state.first_output_at = None;
        shared.decode_done.store(false, Ordering::Relaxed);
    }
}

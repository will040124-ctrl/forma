//! Offline rhythm for MAD. Times here are seconds from the start of the
//! audible track (not file time for a CUE, and not the shifted lyric clock).
//! Only bounded 10 ms features survive decoding. No PCM reaches the UI.
use forma_audio::Decoder;
use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
pub(crate) mod playback;
pub(crate) use playback::Analysis;

const HZ: usize = 100;
const LIMIT: f64 = 20. * 60.;
const MAX_BINS: usize = HZ * LIMIT as usize;

/// One visual family per recording. Keep the identity stable across verses,
/// even when a quiet bridge would be classified differently on its own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
#[repr(u8)]
pub(crate) enum MadElement {
    Sun = 1,
    Orbit = 2,
    Rift = 3,
    Tide = 4,
    #[default]
    #[serde(other)]
    Auto = 0,
}

impl MadElement {
    pub const ALL: [Self; 5] = [Self::Auto, Self::Sun, Self::Orbit, Self::Rift, Self::Tide];

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => crate::i18n::text("自动", "Auto"),
            Self::Sun => crate::i18n::text("日轮", "Sun"),
            Self::Orbit => crate::i18n::text("星轨", "Orbit"),
            Self::Rift => crate::i18n::text("断层", "Rift"),
            Self::Tide => crate::i18n::text("潮汐", "Tide"),
        }
    }

    pub fn resolve(self, map: Option<&MusicMap>) -> Self {
        if self == Self::Auto {
            map.map_or(Self::Sun, |m| m.element)
        } else {
            self
        }
    }

    fn from_bins(bins: &[[u8; 4]]) -> Self {
        // Ignore sustained silence. Combine transient density with the
        // fraction of the song that has a stable local pulse, not genre tags.
        let mut active = 0;
        let mut regular = 0;
        let mut slow = 0;
        let mut fast = 0;
        let mut attacks = 0;
        for &[level, attack, period, silence] in bins {
            if silence > 0 || level < 12 {
                continue;
            }
            active += 1;
            attacks += usize::from(attack >= 125);
            if period != 0 {
                regular += 1;
                slow += usize::from(period >= 59);
                fast += usize::from(period <= 45);
            }
        }
        if regular * 3 < active || attacks * HZ * 2 < active {
            Self::Tide
        } else if slow * 2 > regular {
            Self::Orbit
        } else if fast * 2 > regular || attacks * HZ * 10 > active * 26 {
            Self::Rift
        } else {
            Self::Sun
        }
    }
}

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub(crate) struct Motion {
    pub energy: f32,
    pub accent: f32,
    pub quiet: f32,
}

// Smoothed level, transient, local beat interval (10ms units), silence mask.
#[derive(Debug, PartialEq)]
pub(crate) struct MusicMap {
    bins: Vec<[u8; 4]>,
    bands: [f32; 2],
    recording: u64,
    pub element: MadElement,
    // Derived on the decoder thread, including when loading an old cache.
    phrases: Vec<Phrase>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Phrase {
    pub at: f64,
    pub energy: u8,
    pub pulsed: bool,
}

#[derive(Clone)]
pub(crate) struct SyncMap {
    pub map: Arc<MusicMap>,
    pub offset: f64,
}

impl SyncMap {
    pub fn motion(&self, t: f64) -> Motion {
        self.map.sample(t + self.offset)
    }

    // Snap only to supported musical attacks. A camera may lead a syllable
    // slightly, but it must be in place by the first frame of the new line.
    pub fn cut(&self, t: f64) -> f64 {
        let at = t + self.offset;
        let end = bin(at).min(self.map.bins.len().saturating_sub(1));
        let mut best = 0.;
        let mut result = t;
        for i in end.saturating_sub(23)..=end {
            let [_, attack, period, _] = self.map.bins[i];
            let dt = at - i as f64 / HZ as f64;
            if !(0.0..=0.23).contains(&dt) || attack < 115 || (period == 0 && attack < 198) {
                continue;
            }
            let score = attack as f64 - dt * 280.;
            if score > best {
                best = score;
                result = t - dt;
            }
        }
        result.max(0.)
    }

    pub fn hold(&self, t: f64) -> Option<f64> {
        let a = bin(t + self.offset);
        let bins = self.map.bins.get(a..)?;
        let phrase = &bins[..bins.len().min(2 * HZ)];
        if phrase.is_empty() {
            return None;
        }
        let energy = phrase.iter().map(|v| v[0] as usize).sum::<usize>() / phrase.len();
        let interval = phrase.iter().find(|v| v[2] > 0)?[2] as f64 / HZ as f64;
        // Half a phrase more space in sparse passages, without cutting
        // every time a snare fires.
        Some((interval * if energy < 105 { 12. } else { 8. }).clamp(2.6, 8.))
    }
}

fn bin(t: f64) -> usize {
    (t * HZ as f64).floor() as usize
}
fn byte(v: f32) -> u8 {
    (v.clamp(0., 1.) * 255.).round() as u8
}

impl MusicMap {
    pub fn duration(&self) -> f64 {
        self.bins.len() as f64 / HZ as f64
    }

    pub fn phrases_at(&self, time: f64) -> (usize, Phrase, Option<Phrase>) {
        let i = self
            .phrases
            .partition_point(|p| p.at <= time)
            .saturating_sub(1);
        (i, self.phrases[i], self.phrases.get(i + 1).copied())
    }

    pub(crate) fn profile(&self) -> Option<crate::sonic::Profile> {
        let mut profile = crate::sonic::Profile::measure(&self.bins, self.bands)?;
        profile.recording = self.recording;
        Some(profile)
    }

    fn new(bins: Vec<[u8; 4]>, bands: [f32; 2], recording: u64) -> Option<Self> {
        if !(10..=MAX_BINS).contains(&bins.len()) {
            return None;
        }
        // For recordings without words, look for a real attack around the
        // next phrase. If the pulse is uncertain, allow a longer steady view.
        let mut phrases = Vec::new();
        let mut at = 0;
        while at < bins.len() {
            let ahead = &bins[at..(at + 2 * HZ).min(bins.len())];
            let mean = |part: &[[u8; 4]]| {
                (part.iter().map(|b| b[0] as usize).sum::<usize>() / part.len()) as u8
            };
            let period = ahead.iter().find(|b| b[2] > 0).map(|b| b[2] as usize);
            let length = period.map_or(8 * HZ, |p| {
                (p * if mean(ahead) < 105 { 12 } else { 8 }).clamp(3 * HZ, 8 * HZ)
            });
            let target = at + length;
            let end = if target + 2 * HZ >= bins.len() {
                bins.len()
            } else {
                (target - 36..=target + 36)
                    .filter(|&i| bins[i][1] >= 115)
                    .max_by_key(|&i| bins[i][1] as isize - 3 * i.abs_diff(target) as isize)
                    .unwrap_or(target)
            };
            let phrase = Phrase {
                at: at as f64 / HZ as f64,
                energy: mean(&bins[at..end]),
                pulsed: period.is_some(),
            };
            // Do not keep closing and reopening a still frame in a drone
            // or in a long silence with no credible pulse.
            if phrases.last().is_none_or(|p: &Phrase| {
                p.pulsed || phrase.pulsed || (p.energy < 38) != (phrase.energy < 38)
            }) {
                phrases.push(phrase);
            }
            at = end;
        }
        let element = MadElement::from_bins(&bins);
        Some(Self {
            bins,
            bands,
            recording,
            phrases,
            element,
        })
    }

    pub fn sample(&self, t: f64) -> Motion {
        if t < 0. || !t.is_finite() {
            return Motion::default();
        }
        let i = bin(t);
        let Some(v) = self.bins.get(i) else {
            return Motion::default();
        };
        let f = (t * HZ as f64 - i as f64) as f32;
        let next = self.bins.get(i + 1).unwrap_or(v);
        let value = |k: usize| ((1. - f) * v[k] as f32 + f * next[k] as f32) / 255.;
        let mut accent = 0f32;
        // Read the decay directly from the map. Seeks never need to warm up.
        for (age, peak) in self.bins[i.saturating_sub(31)..=i].iter().rev().enumerate() {
            if peak[1] > 0 {
                let strength = peak[1] as f32 / 255.;
                accent = accent.max(strength * (-(age as f32 + f) * 0.14).exp());
            }
        }
        Motion {
            energy: value(0),
            accent,
            quiet: value(3),
        }
    }

    pub(crate) fn decode(path: &Path, start: f64, seconds: f64, stop: &AtomicBool) -> Option<Self> {
        if !start.is_finite()
            || start < 0.
            || !(0.1..=LIMIT).contains(&seconds)
            || stop.load(Ordering::Relaxed)
        {
            return None;
        }
        let mut decoder = Decoder::open(path).ok()?;
        let channels = decoder.spec().channels as usize;
        let rate = decoder.spec().sample_rate as usize;
        if !(1..=32).contains(&channels) || !(8000..=384000).contains(&rate) {
            return None;
        }
        // Packet seeks can land just before a CUE boundary.
        let actual = if start > 0. {
            decoder.seek_position(start).ok()?
        } else {
            0.
        };
        if actual > start + 0.01 {
            return None;
        }
        let mut skip = ((start - actual).max(0.) * rate as f64).round() as usize;
        let count = (seconds * rate as f64).round() as usize;
        let mut seq = Vec::with_capacity(bin(seconds) + 1);
        let mut pos = 0;
        let mut block = Vec::new();
        let mut low = vec![0f32; channels];
        let mut mid = low.clone();
        let coeff = |hz: f32| 1. - (-std::f32::consts::TAU * hz / rate as f32).exp();
        let (bass, treble) = (coeff(155.), coeff(2700.));
        let mut sums = [0f32; 3];
        let mut n = 0;
        while pos < count {
            if stop.load(Ordering::Relaxed) {
                return None;
            }
            block.clear();
            let eof = decoder.next_chunk(&mut block).ok()?;
            let frames = block.chunks_exact(channels);
            let discard = skip.min(frames.len());
            skip -= discard;
            for frame in frames.skip(discard).take(count - pos) {
                // Sum per-channel power so opposite-polarity stereo survives.
                for (c, &v) in frame.iter().enumerate() {
                    low[c] += bass * (v - low[c]);
                    mid[c] += treble * (v - mid[c]);
                    sums[0] += low[c] * low[c];
                    sums[1] += (mid[c] - low[c]).powi(2);
                    sums[2] += (v - mid[c]).powi(2);
                }
                n += channels;
                pos += 1;
                if pos * HZ >= (seq.len() + 1) * rate || pos == count {
                    seq.push(sums.map(|s| (s / n as f32).sqrt()));
                    n = 0;
                    sums = [0.; 3];
                }
            }
            if eof {
                break;
            }
        }
        if pos + rate / 4 < count || stop.load(Ordering::Relaxed) {
            return None;
        }
        Self::analyse(&seq, stop)
    }

    fn analyse(seq: &[[f32; 3]], stop: &AtomicBool) -> Option<Self> {
        if seq.len() < 10 || seq.len() > MAX_BINS {
            return None;
        }
        let levels: Vec<_> = seq.iter().map(|v| v.iter().sum::<f32>()).collect();
        let mut sorted = levels.clone();
        let n = levels.len();
        let peak = sorted
            .select_nth_unstable_by(n * 97 / 100, f32::total_cmp)
            .1
            .to_owned();
        let peak = peak.max(sorted.into_iter().fold(0f32, f32::max) * 0.08);
        if peak < 0.00001 || !peak.is_finite() {
            return None;
        }
        let mut out = vec![[0u8; 4]; n];
        let mut flux = vec![0f32; n];
        let mut smooth = levels[0] / peak;
        let mut run = 0;
        for (i, v) in seq.iter().enumerate() {
            let level = (levels[i] / peak).min(1.25);
            smooth += (level - smooth) * if level > smooth { 0.11 } else { 0.026 };
            out[i][0] = byte(smooth);
            if level < 0.035 {
                run += 1
            }
            if level >= 0.035 || i == n - 1 {
                let end = if level < 0.035 { i + 1 } else { i };
                if run >= 36 {
                    for j in end - run..end {
                        let edge = (end - j - 1).min(j - (end - run));
                        out[j][3] = byte(edge as f32 / 14.);
                    }
                }
                run = 0;
            }
            if i > 0 {
                let prev = seq[i.saturating_sub(2)];
                flux[i] = [1.55, 0.86, 0.74]
                    .iter()
                    .enumerate()
                    .map(|(k, w)| w * (v[k] - prev[k]).max(0.) / peak)
                    .sum::<f32>();
            }
        }
        let mut peaks = Vec::<usize>::new();
        for i in 1..n - 1 {
            if flux[i] < 0.05 || flux[i] <= flux[i - 1] || flux[i] < flux[i + 1] {
                continue;
            }
            let history = &flux[i.saturating_sub(32)..i];
            let floor = history.iter().sum::<f32>() / history.len() as f32;
            let strength = flux[i] - floor * 1.8;
            if strength < 0.055 {
                continue;
            }
            let weight = byte((strength * 1.28).sqrt());
            if let Some(&last) = peaks.last().filter(|&&j| i - j < 12) {
                if weight <= out[last][1] {
                    continue;
                }
                peaks.pop();
                out[last][1] = 0;
            }
            peaks.push(i);
            out[i][1] = weight;
        }
        // Local pulse voting on overlapping windows. Require several actual
        // repeats and prefer strong attacks over subdivisions. No synthetic
        // beat is emitted in a quiet or irregular passage.
        for start in (0..n).step_by(HZ) {
            if stop.load(Ordering::Relaxed) {
                return None;
            }
            let lo = peaks.partition_point(|&x| x < start.saturating_sub(300));
            let hi = peaks.partition_point(|&x| x < start + 400);
            let nearby = &peaks[lo..hi];
            if nearby.len() < 5 {
                continue;
            }
            let mut votes = [0f32; 89];
            let mut support = [0u32; 89];
            for (i, &a) in nearby.iter().enumerate() {
                for &b in &nearby[i + 1..] {
                    let dt = b - a;
                    if dt > 88 {
                        break;
                    }
                    if dt < 29 {
                        continue;
                    }
                    for lag in dt.saturating_sub(2).max(29)..=(dt + 2).min(88) {
                        votes[lag] += f32::from(out[a][1].min(out[b][1]))
                            * (1. - 0.26 * dt.abs_diff(lag) as f32);
                        support[lag] += 1;
                    }
                }
            }
            let Some(lag) = (29..=88)
                .filter(|&j| support[j] >= 4 && support[j] as usize * 4 >= nearby.len())
                .max_by(|&a, &b| votes[a].total_cmp(&votes[b]))
            else {
                continue;
            };
            for row in &mut out[start..(start + HZ).min(n)] {
                row[2] = lag as u8
            }
        }
        // Retain a gain-independent spectrum summary from the same decoder pass.
        // A translated title or different container should not queue the same
        // recording twice. Hash every 10ms band value before normalization.
        use sha2::{Digest, Sha256};
        let mut digest = Sha256::new();
        let mut bands = [0f64; 3];
        for frame in seq {
            for (total, &value) in bands.iter_mut().zip(frame) {
                *total += f64::from(value);
                digest.update(value.to_le_bytes());
            }
        }
        let total = bands.iter().sum::<f64>().max(f64::EPSILON);
        let recording = u64::from_le_bytes(digest.finalize()[..8].try_into().unwrap()).max(1);
        Self::new(
            out,
            [(bands[0] / total) as f32, (bands[2] / total) as f32],
            recording,
        )
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn pulses(step: usize) -> SyncMap {
        let mut samples = vec![[0.18, 0.2, 0.14]; 2400];
        for i in (10..2400).step_by(step) {
            samples[i] = [1., 0.45, 0.25];
        }
        samples[1250..1350].fill([0.; 3]);
        let map = MusicMap::analyse(&samples, &AtomicBool::new(false)).unwrap();
        SyncMap {
            map: Arc::new(map),
            offset: 0.,
        }
    }

    #[test]
    fn follows_local_beats_offset_and_rests_without_integrating_time() {
        let mut fast = pulses(40);
        let slow = pulses(67);
        assert!(fast.hold(4.).unwrap() < slow.hold(4.).unwrap());
        assert!((fast.cut(4.23) - 4.1).abs() < 0.0001);
        let hit = fast.motion(4.101);
        assert!(hit.accent > 0.8);
        assert!(fast.motion(13.).quiet > 0.97);
        assert_eq!(fast.motion(4.101), hit);
        fast.offset = 0.1;
        assert!((fast.cut(4.13) - 4.).abs() < 0.0001);
        assert!(fast.motion(4.001).accent > 0.8);
        assert_eq!(fast.motion(1000.), Motion::default());
    }

    #[test]
    fn element_follows_recording_and_manual_override_wins() {
        let fast = pulses(40);
        let slow = pulses(67);
        assert_eq!(fast.map.element, MadElement::Rift);
        assert_eq!(slow.map.element, MadElement::Orbit);
        assert_eq!(pulses(50).map.element, MadElement::Sun);
        assert_eq!(MadElement::Auto.resolve(Some(&slow.map)), MadElement::Orbit);
        assert_eq!(MadElement::Tide.resolve(Some(&fast.map)), MadElement::Tide);
        assert_eq!(MadElement::Auto.resolve(None), MadElement::Sun);
        assert!(fast.map.phrases.len() > slow.map.phrases.len());
    }

    #[test]
    fn steady_tone_does_not_generate_beats() {
        let stop = AtomicBool::new(false);
        let map = MusicMap::analyse(&vec![[0.3, 0.06, 0.05]; 2400], &stop).unwrap();
        assert!(map.bins.iter().all(|s| s[1] == 0 && s[2] == 0 && s[3] == 0));
        assert_eq!(map.element, MadElement::Tide);
        assert_eq!(map.phrases.len(), 1);
        assert!(MusicMap::analyse(&[[0.; 3]; 100], &stop).is_none());
        stop.store(true, Ordering::Relaxed);
        assert!(MusicMap::analyse(&[[1.; 3]; 100], &stop).is_none());
    }

    #[test]
    fn changing_pulse_rate_is_local() {
        let mut samples = vec![[0.1, 0.1, 0.1]; 2800];
        for i in (5..1400).step_by(50).chain((1405..2800).step_by(65)) {
            samples[i] = [0.85, 0.75, 0.63];
        }
        let map = MusicMap::analyse(&samples, &AtomicBool::new(false)).unwrap();
        assert_eq!(map.bins[550][2], 50);
        assert_eq!(map.bins[2380][2], 65);
    }
}

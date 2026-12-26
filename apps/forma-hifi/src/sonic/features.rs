//! Compact, recording-relative features extracted from the director's 10 ms bins.
//! These describe rhythmic and spectral proximity, not genre or subjective mood.
#[derive(Clone, Copy, Default, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Profile {
    /// Stable digest of the unnormalized time series. Zero means unavailable.
    #[serde(default)]
    pub recording: u64,
    pub energy: f32,
    pub attacks: f32,
    pub pulse: f32,
    pub dynamics: f32,
    pub quiet: f32,
    pub bpm: f32,
    pub bass: f32,
    pub brightness: f32,
}

impl Profile {
    pub(crate) fn valid(&self) -> bool {
        [
            self.energy,
            self.attacks,
            self.pulse,
            self.dynamics,
            self.quiet,
            self.bass,
            self.brightness,
        ]
        .iter()
        .all(|v| (0.0..=1.0).contains(v))
            && self.energy > 0.
            && (self.bpm == 0. || (65.0..=210.0).contains(&self.bpm))
    }

    pub(crate) fn measure(bins: &[[u8; 4]], [bass, brightness]: [f32; 2]) -> Option<Self> {
        if bins.len() < 100 {
            return None;
        }
        let (mut levels, mut periods) = ([0usize; 256], [0usize; 89]);
        let (mut sum, mut attacks, mut silence, mut beats) = (0usize, 0usize, 0usize, 0usize);
        for &[e, a, period, gap] in bins {
            sum += e as usize;
            levels[e as usize] += 1;
            if gap > 0 || e < 6 {
                silence += 1;
                continue;
            }
            attacks += usize::from(a >= 85);
            if (29..=88).contains(&period) {
                periods[period as usize] += 1;
                beats += 1;
            }
        }
        let n = bins.len() as f32;
        if bins.len() - silence < 50 {
            return None;
        }
        let quantile = |q: usize| {
            let mut count = 0;
            for (i, f) in levels.iter().enumerate() {
                count += f;
                if count > q * bins.len() / 100 {
                    return i as f32 / 255.;
                }
            }
            1.
        };
        let pulse = beats as f32 / n;
        let mut bpm = 0.;
        if pulse >= 0.18 && beats >= 100 {
            let peak = (29usize..=88)
                .max_by_key(|&i| {
                    periods[i - 1] + 2 * periods[i] + periods.get(i + 1).copied().unwrap_or(0)
                })
                .unwrap();
            let near = periods[peak - 1..=(peak + 1).min(88)].iter().sum::<usize>();
            if near * 4 >= beats {
                bpm = (6000. / peak as f32).round();
            }
        }
        let value = Self {
            recording: 0,
            energy: sum as f32 / (255. * n),
            attacks: (attacks as f32 * 100. / (6. * n)).min(1.),
            pulse,
            dynamics: quantile(90) - quantile(10),
            quiet: silence as f32 / n,
            bpm,
            bass,
            brightness,
        };
        value.valid().then_some(value)
    }

    pub(crate) fn similarity(self, other: Self) -> f32 {
        let distance = |x: f32, y: f32| (x - y).abs();
        let tempo = match (self.bpm > 0., other.bpm > 0.) {
            (true, true) => ((self.bpm.log2() - other.bpm.log2()).abs() * 1.7).min(1.),
            (false, false) => 0.,
            _ => 0.35,
        };
        let d = 0.20 * distance(self.energy, other.energy)
            + 0.16 * distance(self.attacks, other.attacks)
            + 0.10 * distance(self.pulse, other.pulse)
            + 0.10 * distance(self.dynamics, other.dynamics)
            + 0.06 * distance(self.quiet, other.quiet)
            + 0.14 * tempo
            + 0.12 * distance(self.bass, other.bass)
            + 0.12 * distance(self.brightness, other.brightness);
        (1. - 1.65 * d).clamp(0., 1.)
    }

    pub(crate) fn reason(self, other: Self) -> &'static str {
        use crate::i18n::text as t;
        if self.recording != 0 && self.recording == other.recording {
            t("录音一致", "Same recording")
        } else if self.bpm > 0. && other.bpm > 0. && (self.bpm - other.bpm).abs() <= 5. {
            t("速度接近", "Similar tempo")
        } else if (self.bass - other.bass).abs() + (self.brightness - other.brightness).abs()
            < 0.065
        {
            t("频段分布相近", "Similar frequency balance")
        } else if (self.attacks - other.attacks).abs() < 0.09
            && (self.pulse - other.pulse).abs() < 0.2
        {
            t("节奏疏密相近", "Similar rhythmic density")
        } else if (self.energy - other.energy).abs() < 0.10 {
            t("能量相近", "Similar energy")
        } else if (self.dynamics - other.dynamics).abs() < 0.12 {
            t("强弱起伏相似", "Similar dynamics")
        } else {
            t("综合听感邻近", "Similar overall sound")
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    fn pulse(period: u8, level: u8) -> Vec<[u8; 4]> {
        (0..1000)
            .map(|i| {
                [
                    level,
                    if i % period as usize == 0 { 200 } else { 0 },
                    period,
                    0,
                ]
            })
            .collect()
    }

    #[test]
    fn measures_attacks_not_the_number_of_loud_bins() {
        let bins = pulse(50, 141);
        let p = Profile::measure(&bins, [0.4, 0.1]).unwrap();
        assert!((p.energy - 0.553).abs() < 0.005);
        assert!((p.attacks - 1.0 / 3.).abs() < 0.001);
        assert_eq!(p.bpm, 120.);
        assert_eq!(p.pulse, 1.);
        assert_eq!(p.dynamics, 0.);
    }

    #[test]
    fn no_invented_tempo_or_features() {
        assert!(Profile::measure(&[], [0.; 2]).is_none());
        assert!(Profile::measure(&[[0, 0, 0, 255]; 500], [0.; 2]).is_none());
        let mut a = vec![[130, 0, 0, 0]; 500];
        a[..30].fill([130, 0, 40, 0]);
        let p = Profile::measure(&a, [0.2, 0.2]).unwrap();
        assert_eq!(p.bpm, 0.);
        assert!(p.similarity(p).is_finite());
        assert_eq!(p.similarity(p), 1.);
    }

    #[test]
    fn timbre_and_tempo_both_influence_distance() {
        let a = Profile::measure(&pulse(50, 148), [0.7, 0.02]).unwrap();
        let b = Profile::measure(&pulse(51, 145), [0.67, 0.04]).unwrap();
        let c = Profile::measure(&pulse(50, 148), [0.08, 0.64]).unwrap();
        let d = Profile::measure(&pulse(76, 148), [0.7, 0.02]).unwrap();
        assert!(a.similarity(b) > a.similarity(c));
        assert!(a.similarity(b) > a.similarity(d));
        assert_eq!(a.similarity(b), b.similarity(a));
        assert!(a.similarity(b) <= 1. && a.similarity(c) >= 0.);
        assert!(!a.reason(b).is_empty());
    }
}

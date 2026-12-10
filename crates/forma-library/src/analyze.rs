//! Offline ITU-R BS.1770-4 / EBU R128 ReplayGain & TT-DR Dynamic Range analyzer.
//!
//! Decodes any format supported by `forma-audio::Decoder` (FLAC, WAV, MP3, M4A,
//! OGG, Opus, ALAC, DSD) on a background thread without adding external crates.

use std::f64::consts::PI;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use forma_audio::Decoder;

/// Standard ReplayGain 2.0 reference loudness (-18 LUFS).
const RG_REFERENCE_LUFS: f64 = -18.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LoudnessAnalysis {
    pub integrated_lufs: f32,
    pub track_gain_db: f32,
    pub sample_peak: f32,
    pub dr: u8,
    /// Mean gated block energy (linear power) used for true multi-track album loudness.
    pub gated_energy: f64,
    pub gated_blocks: usize,
}

#[derive(Clone, Copy)]
struct Biquad64 {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    z1: f64,
    z2: f64,
}

impl Biquad64 {
    fn new(b0: f64, b1: f64, b2: f64, a1: f64, a2: f64) -> Self {
        Self {
            b0,
            b1,
            b2,
            a1,
            a2,
            z1: 0.0,
            z2: 0.0,
        }
    }

    #[inline]
    fn process(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }

    /// ITU-R BS.1770-4 Stage 1 K-weighting pre-filter (high shelf +4.0 dB at ~1681.97 Hz)
    /// computed via bilinear transform for arbitrary `sample_rate`.
    fn k_weight_stage1(sample_rate: f64) -> Self {
        let db = 3.999_843_853_973_347_f64;
        let f0 = 1681.974_450_955_533_f64;
        let q = 0.707_175_236_955_419_6_f64;
        let k = (PI * f0 / sample_rate).tan();
        let vh = 10.0_f64.powf(db / 20.0);
        let vb = vh.powf(0.499_666_774_154_541_6);
        let a0 = 1.0 + k / q + k * k;
        let b0 = (vh + vb * k / q + k * k) / a0;
        let b1 = 2.0 * (k * k - vh) / a0;
        let b2 = (vh - vb * k / q + k * k) / a0;
        let a1 = 2.0 * (k * k - 1.0) / a0;
        let a2 = (1.0 - k / q + k * k) / a0;
        Self::new(b0, b1, b2, a1, a2)
    }

    /// ITU-R BS.1770-4 Stage 2 RLB high-pass filter (~38.135 Hz) via bilinear transform.
    fn k_weight_stage2(sample_rate: f64) -> Self {
        let f0 = 38.135_470_876_024_44_f64;
        let q = 0.500_327_037_323_877_3_f64;
        let k = (PI * f0 / sample_rate).tan();
        let a0 = 1.0 + k / q + k * k;
        let a1 = 2.0 * (k * k - 1.0) / a0;
        let a2 = (1.0 - k / q + k * k) / a0;
        Self::new(1.0 / a0, -2.0 / a0, 1.0 / a0, a1, a2)
    }
}

/// Analyzes one audio file for EBU R128 integrated loudness, ReplayGain 2.0 gain,
/// sample peak, and TT-Meter Dynamic Range (`DR`).
pub fn analyze_track_loudness(path: &Path, cancel: &AtomicBool) -> Result<LoudnessAnalysis, String> {
    let mut decoder = Decoder::open(path).map_err(|e| format!("无法解码音频进行响度分析: {e:?}"))?;
    let spec = decoder.spec().clone();
    let sr = spec.sample_rate.max(8_000) as f64;
    let ch = (spec.channels as usize).clamp(1, 8);

    let mut stage1 = vec![Biquad64::k_weight_stage1(sr); ch];
    let mut stage2 = vec![Biquad64::k_weight_stage2(sr); ch];

    // 100ms hop accumulators for EBU R128 400ms overlapping momentary blocks
    let hop_frames = ((sr * 0.1).round() as usize).max(1);
    let mut hop_energy = vec![0.0_f64; ch];
    let mut hop_count = 0usize;
    let mut hop_ring: Vec<[f64; 8]> = Vec::new();
    let mut block_powers: Vec<f64> = Vec::new();

    // 3-second blocks for TT-Meter DR calculation
    let dr_block_frames = ((sr * 3.0).round() as usize).max(1);
    let mut dr_sum_sq = vec![0.0_f64; ch];
    let mut dr_peak = vec![0.0_f64; ch];
    let mut dr_count = 0usize;
    let mut dr_rms_blocks: Vec<Vec<f64>> = vec![Vec::new(); ch];
    let mut dr_peak_blocks: Vec<Vec<f64>> = vec![Vec::new(); ch];

    let mut sample_peak = 0.0_f64;
    let mut chunk = Vec::with_capacity(8192);

    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("已取消响度扫描".into());
        }
        chunk.clear();
        let eof = decoder
            .next_chunk(&mut chunk)
            .map_err(|e| format!("解码失败: {e:?}"))?;

        for frame in chunk.chunks_exact(ch) {
            for c in 0..ch {
                let raw = f64::from(frame[c]);
                let abs = raw.abs();
                if abs > sample_peak {
                    sample_peak = abs;
                }
                dr_sum_sq[c] += raw * raw;
                if abs > dr_peak[c] {
                    dr_peak[c] = abs;
                }
                let k1 = stage1[c].process(raw);
                let k2 = stage2[c].process(k1);
                hop_energy[c] += k2 * k2;
            }
            hop_count += 1;
            dr_count += 1;

            if hop_count >= hop_frames {
                let mut e = [0.0_f64; 8];
                for c in 0..ch {
                    e[c] = hop_energy[c] / hop_count as f64;
                    hop_energy[c] = 0.0;
                }
                hop_count = 0;
                hop_ring.push(e);
                if hop_ring.len() >= 4 {
                    let start = hop_ring.len() - 4;
                    let mut block_z = 0.0_f64;
                    for c in 0..ch {
                        // BS.1770 channel weighting (L/R/C = 1.0, surrounds = 1.41, LFE skipped)
                        let weight = match (ch, c) {
                            (6, 3) => 0.0,
                            (6, 4 | 5) => 1.41,
                            _ => 1.0,
                        };
                        let mean_c = 0.25
                            * (hop_ring[start][c]
                                + hop_ring[start + 1][c]
                                + hop_ring[start + 2][c]
                                + hop_ring[start + 3][c]);
                        block_z += weight * mean_c;
                    }
                    block_powers.push(block_z);
                }
            }

            if dr_count >= dr_block_frames {
                for c in 0..ch {
                    let rms = (2.0 * dr_sum_sq[c] / dr_count as f64).sqrt();
                    dr_rms_blocks[c].push(rms);
                    dr_peak_blocks[c].push(dr_peak[c]);
                    dr_sum_sq[c] = 0.0;
                    dr_peak[c] = 0.0;
                }
                dr_count = 0;
            }
        }

        if eof {
            break;
        }
    }

    // Flush short tracks (< 400ms or < 3s) so tiny clips still yield sensible numbers.
    if block_powers.is_empty() && hop_count > 0 {
        let mut z = 0.0_f64;
        for c in 0..ch {
            z += hop_energy[c] / hop_count as f64;
        }
        block_powers.push(z);
    }
    if dr_rms_blocks[0].is_empty() && dr_count > 0 {
        for c in 0..ch {
            dr_rms_blocks[c].push((2.0 * dr_sum_sq[c] / dr_count as f64).sqrt());
            dr_peak_blocks[c].push(dr_peak[c]);
        }
    }

    // EBU R128 two-stage loudness gating (-70 LUFS absolute, then -10 LU relative)
    let abs_threshold = 10.0_f64.powf((-70.0 + 0.691) / 10.0);
    let abs_gated: Vec<f64> = block_powers
        .iter()
        .copied()
        .filter(|&p| p > abs_threshold)
        .collect();
    let (integrated_lufs, gated_energy, gated_blocks) = if abs_gated.is_empty() {
        (-70.0_f64, 0.0_f64, 0usize)
    } else {
        let mean_abs = abs_gated.iter().sum::<f64>() / abs_gated.len() as f64;
        let rel_threshold = mean_abs * 10.0_f64.powf(-10.0 / 10.0);
        let rel_gated: Vec<f64> = abs_gated
            .into_iter()
            .filter(|&p| p > rel_threshold)
            .collect();
        if rel_gated.is_empty() {
            (-0.691 + 10.0 * mean_abs.max(1e-12).log10(), mean_abs, 1)
        } else {
            let mean_rel = rel_gated.iter().sum::<f64>() / rel_gated.len() as f64;
            (
                -0.691 + 10.0 * mean_rel.max(1e-12).log10(),
                mean_rel,
                rel_gated.len(),
            )
        }
    };

    let track_gain_db = (RG_REFERENCE_LUFS - integrated_lufs).clamp(-24.0, 18.0) as f32;
    let peak = (sample_peak as f32).clamp(1e-6, 4.0);

    // TT-Meter DR computation across channels
    let mut ch_drs = Vec::with_capacity(ch);
    for c in 0..ch {
        let rms_list = &mut dr_rms_blocks[c];
        let peak_list = &mut dr_peak_blocks[c];
        if rms_list.is_empty() {
            continue;
        }
        rms_list.sort_by(|a, b| b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal));
        peak_list.sort_by(|a, b| b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal));
        let top_n = ((rms_list.len() as f64 * 0.2).ceil() as usize).clamp(1, rms_list.len());
        let top_rms = (rms_list[..top_n].iter().map(|v| v * v).sum::<f64>() / top_n as f64).sqrt();
        let ref_peak = if peak_list.len() >= 2 {
            peak_list[1]
        } else {
            peak_list[0]
        };
        if top_rms > 1e-9 && ref_peak > 1e-9 {
            let dr_db = 20.0 * (ref_peak / top_rms).log10();
            if dr_db.is_finite() {
                ch_drs.push(dr_db.clamp(1.0, 24.0));
            }
        }
    }
    let dr = if ch_drs.is_empty() {
        0
    } else {
        (ch_drs.iter().sum::<f64>() / ch_drs.len() as f64)
            .round()
            .clamp(1.0, 24.0) as u8
    };

    Ok(LoudnessAnalysis {
        integrated_lufs: integrated_lufs as f32,
        track_gain_db,
        sample_peak: peak,
        dr,
        gated_energy,
        gated_blocks,
    })
}

/// Aggregates per-track loudness analyses into an album-wide `(album_gain_db, album_peak)`.
pub fn compute_album_gain(tracks: &[LoudnessAnalysis]) -> Option<(f32, f32)> {
    let mut total_energy = 0.0_f64;
    let mut total_blocks = 0usize;
    let mut max_peak = 0.0_f32;
    for t in tracks {
        max_peak = max_peak.max(t.sample_peak);
        if t.gated_blocks > 0 && t.gated_energy > 0.0 {
            total_energy += t.gated_energy * t.gated_blocks as f64;
            total_blocks += t.gated_blocks;
        }
    }
    if total_blocks == 0 || total_energy <= 0.0 {
        return None;
    }
    let mean = total_energy / total_blocks as f64;
    let album_lufs = -0.691 + 10.0 * mean.log10();
    let gain = (RG_REFERENCE_LUFS - album_lufs).clamp(-24.0, 18.0) as f32;
    Some((gain, max_peak.max(1e-6)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn write_sine_wav(path: &Path, sr: u32, secs: f32, amp: f32) {
        let frames = (sr as f32 * secs) as usize;
        let mut pcm = Vec::with_capacity(frames * 4);
        for i in 0..frames {
            let s = ((2.0 * std::f32::consts::PI * 1000.0 * i as f32 / sr as f32).sin() * amp
                * 32767.0) as i16;
            pcm.extend_from_slice(&s.to_le_bytes());
            pcm.extend_from_slice(&s.to_le_bytes());
        }
        let mut f = std::fs::File::create(path).unwrap();
        f.write_all(b"RIFF").unwrap();
        f.write_all(&(36 + pcm.len() as u32).to_le_bytes()).unwrap();
        f.write_all(b"WAVEfmt ").unwrap();
        f.write_all(&16u32.to_le_bytes()).unwrap();
        f.write_all(&1u16.to_le_bytes()).unwrap();
        f.write_all(&2u16.to_le_bytes()).unwrap();
        f.write_all(&sr.to_le_bytes()).unwrap();
        f.write_all(&(sr * 4).to_le_bytes()).unwrap();
        f.write_all(&4u16.to_le_bytes()).unwrap();
        f.write_all(&16u16.to_le_bytes()).unwrap();
        f.write_all(b"data").unwrap();
        f.write_all(&(pcm.len() as u32).to_le_bytes()).unwrap();
        f.write_all(&pcm).unwrap();
    }

    #[test]
    fn analyzes_ebu_r128_loudness_replaygain_and_album_gain() {
        let dir = std::env::temp_dir().join("forma_lib_analyze_test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let loud = dir.join("loud.wav");
        let quiet = dir.join("quiet.wav");
        write_sine_wav(&loud, 44_100, 1.0, 0.8);
        write_sine_wav(&quiet, 44_100, 1.0, 0.2);

        let cancel = AtomicBool::new(false);
        let a_loud = analyze_track_loudness(&loud, &cancel).expect("analyze loud");
        let a_quiet = analyze_track_loudness(&quiet, &cancel).expect("analyze quiet");

        assert!(a_loud.integrated_lufs > a_quiet.integrated_lufs + 10.0);
        assert!(a_loud.track_gain_db < a_quiet.track_gain_db - 10.0);
        assert!((a_loud.sample_peak - 0.8).abs() < 0.02);
        assert!((a_quiet.sample_peak - 0.2).abs() < 0.02);

        let (album_gain, album_peak) =
            compute_album_gain(&[a_loud, a_quiet]).expect("album gain");
        assert!(album_gain > a_loud.track_gain_db && album_gain < a_quiet.track_gain_db);
        assert!((album_peak - 0.8).abs() < 0.02);

        let _ = std::fs::remove_dir_all(&dir);
    }
}

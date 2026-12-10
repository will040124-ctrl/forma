//! Audiophile duplicate detector: groups matching tracks and ranks copies by
//! fidelity (`DSD > Hi-Res Lossless > CD Lossless > Lossy`) so lossless masters
//! are always recommended to keep.

use std::collections::BTreeMap;

use crate::Track;

#[derive(Clone, Debug, PartialEq)]
pub struct DuplicateItem {
    pub track_index: usize,
    pub quality_score: u64,
    pub keep_recommended: bool,
    pub quality_summary: String,
    pub file_bytes: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DuplicateGroup {
    pub title: String,
    pub artist: String,
    pub items: Vec<DuplicateItem>,
}

fn normalize_key(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '·' | '-' | '_' | '（' | '）' | '(' | ')' | '[' | ']'))
        .flat_map(|c| c.to_lowercase())
        .collect()
}

/// Computes an audiophile fidelity ranking score for `track`.
/// Higher score = strictly superior archival quality.
pub fn fidelity_score(track: &Track, file_bytes: u64) -> u64 {
    let codec_upper = track.spec.codec.to_ascii_uppercase();
    let tier: u64 = if codec_upper.starts_with("DSD") {
        4_000_000_000_000
    } else if track.is_hires() {
        3_000_000_000_000
    } else if track.lossless {
        2_000_000_000_000
    } else {
        1_000_000_000_000
    };
    let rate_bits = (track.spec.sample_rate as u64)
        .saturating_mul(track.spec.bit_depth.max(16) as u64)
        .saturating_mul(100);
    // Prefer standalone files over CUE sheets only as a minor tie-breaker,
    // and larger bitrate/file size within the same tier.
    let size_tie = (file_bytes / 1024).min(99_999_999);
    let cue_penalty = if track.cue_start.is_some() { 0 } else { 100_000_000 };
    tier + rate_bits + cue_penalty + size_tie
}

fn quality_summary(track: &Track, file_bytes: u64) -> String {
    let rate_khz = track.spec.sample_rate as f32 / 1000.0;
    let rate_str = if (rate_khz - rate_khz.round()).abs() < 0.05 {
        format!("{}kHz", rate_khz.round() as u32)
    } else {
        format!("{rate_khz:.1}kHz")
    };
    let mb = file_bytes as f64 / (1024.0 * 1024.0);
    if track.spec.bit_depth > 0 {
        format!(
            "{} · {}bit/{} · {:.1} MB",
            track.spec.codec, track.spec.bit_depth, rate_str, mb
        )
    } else {
        format!("{} · {} · {:.1} MB", track.spec.codec, rate_str, mb)
    }
}

/// Scans `tracks` and returns duplicate groups (2+ copies sharing normalized
/// `(title, artist)` and compatible duration within ±8 seconds), sorted with
/// the highest-fidelity copy first (`keep_recommended = true`).
pub fn find_duplicates(tracks: &[Track]) -> Vec<DuplicateGroup> {
    let mut buckets: BTreeMap<(String, String), Vec<usize>> = BTreeMap::new();
    for (idx, track) in tracks.iter().enumerate() {
        let t = normalize_key(&track.title);
        if t.is_empty() {
            continue;
        }
        let a = normalize_key(&track.artist);
        buckets.entry((t, a)).or_default().push(idx);
    }

    let mut groups = Vec::new();
    for indices in buckets.into_values() {
        if indices.len() < 2 {
            continue;
        }
        // Cluster by duration proximity (±8s) so short interludes/live edits aren't merged.
        let mut clusters: Vec<Vec<usize>> = Vec::new();
        for idx in indices {
            let dur = tracks[idx].duration;
            if let Some(cluster) = clusters.iter_mut().find(|c| {
                let ref_dur = tracks[c[0]].duration;
                ref_dur <= 0.0 || dur <= 0.0 || (ref_dur - dur).abs() <= 8.0
            }) {
                cluster.push(idx);
            } else {
                clusters.push(vec![idx]);
            }
        }

        for cluster in clusters {
            if cluster.len() < 2 {
                continue;
            }
            let mut items: Vec<DuplicateItem> = cluster
                .into_iter()
                .map(|track_index| {
                    let track = &tracks[track_index];
                    let file_bytes = std::fs::metadata(&track.path).map(|m| m.len()).unwrap_or(0);
                    DuplicateItem {
                        track_index,
                        quality_score: fidelity_score(track, file_bytes),
                        keep_recommended: false,
                        quality_summary: quality_summary(track, file_bytes),
                        file_bytes,
                    }
                })
                .collect();
            items.sort_by(|a, b| b.quality_score.cmp(&a.quality_score));
            if let Some(first) = items.first_mut() {
                first.keep_recommended = true;
            }
            let lead = &tracks[items[0].track_index];
            groups.push(DuplicateGroup {
                title: lead.title.clone(),
                artist: lead.artist.clone(),
                items,
            });
        }
    }

    groups.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()));
    groups
}

#[cfg(test)]
mod tests {
    use super::*;
    use forma_audio::AudioSpec;
    use std::path::PathBuf;

    fn mock_track(title: &str, artist: &str, codec: &str, sr: u32, bits: u16, lossless: bool, dur: f64) -> Track {
        Track {
            path: PathBuf::from(format!("D:\\Music\\{title}.{codec}")),
            title: title.into(),
            artist: artist.into(),
            album: "Test".into(),
            online_album_id: None,
            album_artist: None,
            published: None,
            track_no: 1,
            disc_no: 1,
            genre: None,
            cue_start: None,
            cue_end: None,
            rg_track_gain: None,
            rg_track_peak: None,
            rg_album_gain: None,
            rg_album_peak: None,
            dr: None,
            duration: dur,
            spec: AudioSpec {
                sample_rate: sr,
                channels: 2,
                bit_depth: bits,
                codec: codec.into(),
            },
            lossless,
            cover: None,
        }
    }

    #[test]
    fn groups_duplicates_and_recommends_hires_master_over_lossy() {
        let tracks = vec![
            mock_track("夜航船", "林岸", "MP3", 44_100, 0, false, 240.0),
            mock_track("夜航船", "林岸", "FLAC", 96_000, 24, true, 241.0),
            mock_track("夜航船", "林岸", "FLAC", 44_100, 16, true, 240.5),
            mock_track("夜航船", "林岸", "FLAC", 96_000, 24, true, 390.0), // live extended version
        ];
        let groups = find_duplicates(&tracks);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].items.len(), 3);
        assert_eq!(groups[0].items[0].track_index, 1); // 24/96 Hi-Res master first!
        assert!(groups[0].items[0].keep_recommended);
        assert!(!groups[0].items[1].keep_recommended);
        assert!(!groups[0].items[2].keep_recommended);
        assert_eq!(groups[0].items[2].track_index, 0); // MP3 ranked lowest!
    }
}

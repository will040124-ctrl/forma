//! Explicit playlist check. Resolve metadata only. Never start playback or
//! persist temporary URLs. The interactive relay has its own task.
use super::*;
use crate::catalog::{Identity, identity, same_recording};
use std::collections::HashSet;
use tokio::time::timeout;

pub(crate) struct Batch {
    pub serial: u64,
    pub entries: Vec<(usize, OnlineSong)>,
    pub providers: Vec<String>,
    pub split: HashSet<Identity>,
    pub preferred: HashSet<Identity>,
    pub quality: Quality,
}

#[derive(Clone)]
pub(crate) struct Checked {
    pub serial: u64,
    pub index: usize,
    pub issue: Option<&'static str>,
    pub candidate: Option<OnlineSong>,
}

// Network errors say nothing about a song's availability. Surface them for
// retry instead of offering to rewrite a list after a transient outage.
async fn probe(
    omni: &Omni,
    song: &OnlineSong,
    quality: Quality,
) -> Result<Option<&'static str>, ()> {
    if !valid_online_id(&song.provider, &song.id) {
        return Ok(Some("编号失效"));
    }
    let track = song.as_track();
    let mut reason = "暂无可用版本";
    let levels = quality_chain(quality, |q| omni.resolve_audio_quality(&song.provider, q));
    for (level, _) in levels {
        match omni.resolve_audio_source(&track, level).await {
            Ok(audio) if audio.preview => reason = "仅可试听",
            Ok(audio) if !audio.url.trim().is_empty() => return Ok(None),
            Ok(_) | Err(OmniError::Unavailable) => {}
            Err(OmniError::SubscriptionRequired) => reason = "需要会员",
            Err(OmniError::SignedOut) => return Ok(Some("需要登录")),
            Err(_) => return Err(()),
        }
    }
    Ok(Some(reason))
}

impl Batch {
    fn ordered_candidates(&self, seed: &OnlineSong, mut songs: Vec<OnlineSong>) -> Vec<OnlineSong> {
        if self.split.contains(&identity(seed)) {
            return vec![];
        }
        songs.retain(|s| {
            s.provider != seed.provider
                && self.providers.contains(&s.provider)
                && valid_online_id(&s.provider, &s.id)
                && !self.split.contains(&identity(s))
                && same_recording(seed, s)
        });
        songs.sort_by_key(|s| {
            (
                !self.preferred.contains(&identity(s)),
                self.providers.iter().position(|p| p == &s.provider),
                s.album != seed.album,
                ((s.duration - seed.duration).abs() * 1000.) as u64,
            )
        });
        songs
    }

    async fn check(&self, omni: Arc<Omni>, index: usize, song: &OnlineSong) -> Checked {
        let mut result = Checked {
            serial: self.serial,
            index,
            issue: None,
            candidate: None,
        };
        if !self.providers.contains(&song.provider) {
            result.issue = Some("未添加音源");
        } else {
            match timeout(Duration::from_secs(12), probe(&omni, song, self.quality)).await {
                Ok(Ok(None)) => return result,
                Ok(Ok(reason)) => result.issue = reason,
                _ => {
                    result.issue = Some("未能验证，请重试");
                    return result;
                }
            }
        }
        if self.split.contains(&identity(song))
            || song.duration <= 0.
            || crate::catalog::recording_key(&song.title, &song.artist).is_none()
        {
            return result;
        }
        let providers = self
            .providers
            .iter()
            .filter(|p| **p != song.provider)
            .cloned()
            .collect();
        let Ok(songs) = combine::candidates(omni.clone(), providers, &LyricQuery::from(song)).await
        else {
            return result;
        };
        for candidate in self.ordered_candidates(song, songs).into_iter().take(6) {
            if matches!(
                timeout(
                    Duration::from_secs(8),
                    probe(&omni, &candidate, self.quality)
                )
                .await,
                Ok(Ok(None))
            ) {
                result.candidate = Some(candidate);
                break;
            }
        }
        result
    }

    pub(super) async fn run(mut self, omni: Arc<Omni>, tx: mpsc::Sender<Evt>) {
        // Process one row at a time. Each individual search already fans out.
        // Check a repeated track once but keep every playlist position editable.
        let mut cache = std::collections::HashMap::<_, Checked>::new();
        for (index, song) in std::mem::take(&mut self.entries) {
            let key = identity(&song);
            let result = if let Some(previous) = cache.get(&key) {
                Checked {
                    index,
                    ..previous.clone()
                }
            } else {
                let result = self.check(omni.clone(), index, &song).await;
                cache.insert(key, result.clone());
                result
            };
            if tx.send(Evt::CheckedPlaylist(result)).is_err() {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::fixture;

    #[test]
    fn playlist_repair_never_crosses_split_or_arrangement_boundaries() {
        let song = |p, id| fixture(p, id, "原曲", "玉", 180.);
        let seed = song("netease", "1");
        let mut batch = Batch {
            serial: 1,
            entries: vec![],
            providers: vec!["qq".into(), "kugou".into(), "netease".into()],
            preferred: HashSet::new(),
            split: HashSet::new(),
            quality: Quality::High,
        };
        let mut live = song("qq", "2");
        live.title.push_str(" (Live)");
        let tracks = vec![
            live,
            song("netease", "3"),
            song("bodian", "4"),
            song("kugou", "5"),
            song("qq", "6"),
        ];
        let ids = |b: &Batch| {
            b.ordered_candidates(&seed, tracks.clone())
                .into_iter()
                .map(|s| s.id)
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(&batch), ["6", "5"]);
        batch.preferred.insert(identity(&tracks[3]));
        assert_eq!(ids(&batch), ["5", "6"]);
        batch.split.insert(identity(&tracks[3]));
        assert_eq!(ids(&batch), ["6"]);
        batch.split.insert(identity(&seed));
        assert!(ids(&batch).is_empty());
    }
}

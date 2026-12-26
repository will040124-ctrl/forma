//! Fan out only to platforms added to this profile. Tasks belong to the
//! caller, so cancelling a query also drops outstanding provider futures.
use super::*;
use crate::catalog::{identity, normalize};
use tokio::task::JoinSet;
use tokio::time::{Duration, timeout};

type SearchResult = Result<Vec<OnlineSong>, String>;
pub(super) async fn from_provider(omni: &Omni, id: &str, query: &str, limit: u32) -> SearchResult {
    if crate::music_sources::find(id).is_none() {
        return Err(crate::i18n::text("未添加此音源", "Add this source first").into());
    }
    let page = match timeout(Duration::from_secs(8), omni.search(id, query, limit, 0)).await {
        Ok(Ok(p)) => p,
        Ok(Err(e)) => return Err(issue(&e).into()),
        Err(_) => return Err(crate::i18n::text("请求超时", "Request timed out").into()),
    };
    Ok(page
        .items
        .iter()
        .filter_map(song)
        .filter(|s| s.provider == id)
        .take(limit as usize)
        .collect())
}

pub(super) async fn search(
    omni: Arc<Omni>,
    tx: mpsc::Sender<Evt>,
    providers: Vec<String>,
    generation: u64,
    query: String,
) {
    let mut tasks = JoinSet::new();
    let mut pending = providers.clone();
    for provider in providers {
        let omni = omni.clone();
        let query = query.clone();
        tasks.spawn(async move {
            let results = from_provider(&omni, &provider, &query, 24).await;
            (provider, results)
        });
    }
    while let Some(result) = tasks.join_next().await {
        let Ok((provider, results)) = result else {
            continue;
        };
        pending.retain(|p| p != &provider);
        let levels = omni.audio_quality_levels(&provider).to_vec();
        if tx
            .send(Evt::Search {
                generation,
                provider,
                levels,
                results,
            })
            .is_err()
        {
            return;
        }
    }
    for provider in pending {
        let _ = tx.send(Evt::Search {
            generation,
            provider,
            levels: vec![],
            results: Err(crate::i18n::text("请求中断", "Request interrupted").into()),
        });
    }
}

fn rank(query: &LyricQuery, mut songs: Vec<(usize, OnlineSong)>) -> Vec<OnlineSong> {
    let title = normalize(&query.title);
    let credits = normalize(&query.artist);
    let mut seen = std::collections::HashSet::new();
    songs.retain(|(_, s)| seen.insert(identity(s)));
    songs.sort_by_key(|(priority, s)| {
        let title_match = lyric_title_match(&title, &normalize(&s.title));
        let artist_match = if credits.is_empty() {
            0
        } else {
            lyric_title_match(&credits, &normalize(&s.artist))
        };
        let delta = if query.duration > 0. && s.duration > 0. {
            ((query.duration - s.duration).abs() * 1000.) as u64
        } else {
            u64::MAX
        };
        (title_match, artist_match, delta / 1500, *priority, delta)
    });
    songs.into_iter().map(|(_, s)| s).collect()
}

pub(super) async fn candidates(
    omni: Arc<Omni>,
    providers: Vec<String>,
    query: &LyricQuery,
) -> SearchResult {
    if providers.is_empty() {
        return Err(crate::i18n::text("尚未添加音乐源", "No music sources added").into());
    }
    let text = format!("{} {}", query.title, query.artist);
    let mut tasks = JoinSet::new();
    for (i, p) in providers.into_iter().enumerate() {
        let omni = omni.clone();
        let text = text.clone();
        tasks.spawn(async move { (i, from_provider(&omni, &p, text.trim(), 12).await) });
    }
    let mut ok = false;
    let mut songs = vec![];
    while let Some(r) = tasks.join_next().await {
        if let Ok((i, Ok(batch))) = r {
            ok = true;
            songs.extend(batch.into_iter().map(|s| (i, s)));
        }
    }
    if !ok {
        return Err(crate::i18n::text("在线搜索失败，请稍后重试", "Online search failed. Try again later.").into());
    }
    Ok(rank(query, songs))
}
pub(super) async fn read_lyrics(
    omni: &Omni,
    song: &OnlineSong,
) -> Result<Option<LoadedLyrics>, String> {
    if !valid_online_id(&song.provider, &song.id) {
        return Err(crate::i18n::text("无效的音源或曲目编号", "Invalid source or track ID").into());
    }
    let id = OnlineId {
        provider: song.provider.clone(),
        id: song.id.clone(),
    };
    match timeout(Duration::from_secs(7), omni.fetch_lyrics(&id)).await {
        Ok(Ok(lyrics)) => Ok(lyrics
            .map(lyrics_page::from_parsed)
            .filter(|l| l.lines.iter().any(|s| !s.text.trim().is_empty()))),
        Ok(Err(_)) => Err(crate::i18n::text("获取歌词失败，请重试", "Couldn’t load lyrics. Try again.").into()),
        Err(_) => Err(crate::i18n::text("获取歌词超时，请重试", "Lyrics request timed out. Try again.").into()),
    }
}

fn richness(l: &LoadedLyrics) -> (bool, bool, bool, usize, usize) {
    let mut timed = 0;
    let mut translated = 0;
    let mut romanized = 0;
    let mut sung = 0;
    for s in &l.lines {
        if s.text.trim().is_empty() || s.text == folia_core::INTERLUDE_TEXT {
            continue;
        }
        sung += 1;
        timed += usize::from(s.words.len() > 1);
        translated += usize::from(s.translation.as_ref().is_some_and(|t| !t.trim().is_empty()));
        romanized += usize::from(
            s.romanization
                .as_ref()
                .is_some_and(|t| !t.trim().is_empty()),
        );
    }
    let threshold = (sung / 6).max(1);
    (
        l.word_timed && timed >= threshold,
        translated >= threshold,
        romanized >= threshold,
        (timed + translated + romanized) * 100 / sung.max(1),
        sung.min(32),
    )
}
fn is_match(query: &LyricQuery, s: &OnlineSong) -> bool {
    let title = normalize(&query.title);
    let artist = normalize(&query.artist);
    let got = normalize(&s.artist);
    let close = query.duration > 0. && s.duration > 0. && (s.duration - query.duration).abs() <= 2.;
    let known = query.duration > 0. && s.duration > 0.;
    automatic_lyric_match(&title, &artist, &s.title, &s.artist)
        && title == normalize(&s.title)
        && if artist.is_empty() {
            close
        } else {
            artist == got && (!known || close)
        }
}

// Deliver the native lyric immediately. A cross-platform upgrade is a whole
// timed edition, never a splice of timestamps from two different recordings.
pub(super) async fn best_lyrics(
    omni: Arc<Omni>,
    tx: mpsc::Sender<Evt>,
    request: LyricRequest,
    query: LyricQuery,
    mut providers: Vec<String>,
    original: Option<&OnlineSong>,
) {
    let mut sent = false;
    let mut score = None;
    if let Some(s) = original {
        providers.retain(|p| p != &s.provider);
        if let Ok(Some(l)) = read_lyrics(&omni, s).await {
            let value = richness(&l);
            score = Some(value);
            if tx
                .send(Evt::Lyrics {
                    request,
                    result: Ok(Some(l)),
                })
                .is_err()
            {
                return;
            }
            sent = true;
            if value.0 && value.1 && value.2 {
                return;
            }
        }
    }
    if !providers.is_empty() && !query.title.trim().is_empty() {
        let best = async {
            let candidates = candidates(omni.clone(), providers, &query).await.ok()?;
            let mut selected = std::collections::HashSet::new();
            let mut tasks = JoinSet::new();
            for (rank, s) in candidates
                .into_iter()
                .filter(|s| is_match(&query, s) && selected.insert(s.provider.clone()))
                .take(5)
                .enumerate()
            {
                let omni = omni.clone();
                tasks.spawn(async move { (rank, read_lyrics(&omni, &s).await) });
            }
            let mut best = None;
            let mut best_key = None;
            while let Some(answer) = tasks.join_next().await {
                if let Ok((rank, Ok(Some(l)))) = answer {
                    let value = richness(&l);
                    let key = (value, std::cmp::Reverse(rank));
                    if score.is_none_or(|original| value > original)
                        && best_key.is_none_or(|prior| key > prior)
                    {
                        best = Some(l);
                        best_key = Some(key);
                    }
                }
            }
            best
        };
        if let Ok(Some(l)) = timeout(Duration::from_secs(12), best).await {
            let _ = tx.send(Evt::Lyrics {
                request,
                result: Ok(Some(l)),
            });
            return;
        }
    }
    if !sent {
        let _ = tx.send(Evt::Lyrics {
            request,
            result: Ok(None),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::fixture;
    #[test]
    fn localized_versions_must_keep_artist_and_timing() {
        let s = fixture("netease", "42", "雪", "顾", 188.);
        let q = LyricQuery::from(&s);
        assert!(is_match(&q, &s));
        assert!(!is_match(&q, &fixture("qq", "42", "雪", "顾", 199.)));
        assert!(!is_match(&q, &fixture("qq", "92", "雪", "王", 188.)));
        assert!(!is_match(&q, &fixture("qq", "42", "雪 (Live)", "顾", 188.)));
    }
    #[test]
    fn word_sync_and_translation_outrank_line_only_lyrics() {
        let base = crate::lyrics_page::LoadedLine {
            text: "海风".into(),
            ..Default::default()
        };
        let mut l = LoadedLyrics {
            lines: vec![base],
            word_timed: false,
        };
        let plain = richness(&l);
        l.lines[0].translation = Some("breeze".into());
        let translated = richness(&l);
        l.lines[0].words = vec![(0., 0.2, "海".into()), (0.2, 1., "风".into())];
        l.word_timed = true;
        let timed = richness(&l);
        l.lines[0].romanization = Some("hai feng".into());
        assert!(plain < translated && translated < timed && timed < richness(&l));
    }
}

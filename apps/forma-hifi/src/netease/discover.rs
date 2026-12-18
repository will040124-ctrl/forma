//! A provider contributes to discovery independently of the active library.
//! History, genres and bookmarks stay on the device. Only an explicit
//! "find more" action sends the displayed artist as a search term.
use super::*;
#[cfg(test)]
mod live;
use chrono::Datelike;
use std::collections::HashSet;
use tokio::time::timeout;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Purpose {
    Update,
    Start,
    Tail,
    Related(String),
}

#[derive(Default)]
pub(crate) struct Page {
    pub songs: Vec<OnlineSong>,
    pub missing: Vec<String>,
    pub editorial: Vec<String>,
}

// Public, non-personal prompts for a signed-out service with no feed.
// The day, provider and page number determine the theme, never user data.
fn theme(id: &str, round: usize) -> &'static str {
    const THEMES: [&str; 24] = [
        "海边",
        "月光",
        "City Pop",
        "钢琴曲",
        "公路",
        "Jazz",
        "夏日",
        "慢舞",
        "民谣",
        "电影原声",
        "春天",
        "Bossa Nova",
        "钢琴三重奏",
        "海风",
        "冬日",
        "小夜曲",
        "电子乐",
        "深夜",
        "管弦乐",
        "咖啡馆",
        "秋天",
        "日落",
        "清晨",
        "吉他",
    ];
    let source = crate::music_sources::CATALOG
        .iter()
        .position(|a| a.id == id)
        .unwrap_or_default();
    let offset = chrono::Local::now().date_naive().num_days_from_ce() as usize;
    THEMES[(offset + source * 5 + (round % THEMES.len()) * 7) % THEMES.len()]
}
async fn native(omni: &Omni, id: &str, daily: bool) -> Vec<OnlineSong> {
    if daily && !omni.has_daily_songs(id) {
        return Vec::new();
    }
    let feed = Collection {
        provider: id.into(),
        id: if daily { "daily_songs" } else { "personal_fm" }.into(),
        kind: if daily {
            CollectionKind::DailySongs
        } else {
            CollectionKind::PersonalFm
        },
        name: if daily { "每日推荐" } else { FM_TITLE }.into(),
        cover_url: None,
        track_count: None,
        creator: None,
        description: None,
        owned: false,
    };
    let Ok(Ok(res)) = timeout(Duration::from_millis(3800), omni.collection_detail(&feed)).await
    else {
        return Vec::new();
    };
    res.tracks
        .iter()
        .filter_map(song)
        .filter(|t| t.provider == id)
        .take(42)
        .collect()
}
async fn feed(omni: &Omni, id: &str, round: usize, mode: &Purpose) -> (Vec<OnlineSong>, bool) {
    if let Purpose::Related(artist) = mode {
        return (
            combine::from_provider(omni, id, artist, 32)
                .await
                .unwrap_or_default(),
            false,
        );
    }
    let (mut songs, mut daily) = tokio::join!(native(omni, id, false), native(omni, id, true));
    songs.append(&mut daily);
    let mut editorial = false;
    if (songs.len() < 10 || round > 0)
        && let Ok(Ok(mut tracks)) = timeout(
            Duration::from_secs(5),
            combine::from_provider(omni, id, theme(id, round), 24),
        )
        .await
    {
        editorial = !tracks.is_empty();
        songs.append(&mut tracks);
    }
    let mut ids = HashSet::new();
    songs.retain(|s| s.provider == id && !s.title.trim().is_empty() && ids.insert(s.id.clone()));
    if !songs.is_empty() {
        let first = round.wrapping_mul(13) % songs.len();
        songs.rotate_left(first);
        songs.truncate(62);
    }
    (songs, editorial)
}

pub(super) async fn fetch(
    omni: Arc<Omni>,
    providers: Vec<String>,
    round: usize,
    mode: Purpose,
) -> Page {
    let mut pending = tokio::task::JoinSet::new();
    let mut responses = std::collections::HashMap::new();
    for id in providers.iter().cloned() {
        let omni = omni.clone();
        let mode = mode.clone();
        pending.spawn(async move {
            let songs = timeout(Duration::from_secs(10), feed(&omni, &id, round, &mode))
                .await
                .unwrap_or_default();
            (id, songs)
        });
    }
    while let Some(result) = pending.join_next().await {
        if let Ok((id, songs)) = result {
            responses.insert(id, songs);
        }
    }
    let mut page = Page::default();
    for id in providers {
        if let Some((songs, editorial)) = responses.remove(&id)
            && !songs.is_empty()
        {
            if editorial {
                page.editorial.push(id);
            }
            page.songs.extend(songs);
        } else {
            page.missing.push(id);
        }
    }
    page
}

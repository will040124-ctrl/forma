use super::*;
use chrono::{DateTime, Days, TimeZone};

#[derive(Default)]
pub(crate) struct Report {
    pub count: usize,
    pub unique: usize,
    pub seconds: f64,
    pub unknown: usize,
    pub completed: usize,
    pub dates: usize,
    pub hours: [u32; 24],
    pub artists: Vec<(String, u32)>,
    pub styles: Vec<(String, u32)>,
    pub providers: Vec<(String, u32)>,
    pub top: Vec<Pick>,
    pub earliest: Option<String>,
}
fn leaders(map: HashMap<String, u32>) -> Vec<(String, u32)> {
    let mut all = map.into_iter().collect::<Vec<_>>();
    all.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    all
}
fn period(now: DateTime<Local>, span: usize) -> chrono::NaiveDate {
    let n = [7, 30, 365].get(span).copied().unwrap_or(7);
    now.date_naive()
        .checked_sub_days(Days::new(n - 1))
        .unwrap_or(now.date_naive())
}
fn add(map: &mut HashMap<String, u32>, name: &str) {
    let name = name.trim();
    if !name.is_empty() && !matches!(name, "未知艺术家" | "未知" | "Unknown") {
        *map.entry(name.to_owned()).or_default() += 1;
    }
}
impl Report {
    pub(super) fn build(state: &AppState, now: DateTime<Local>) -> Self {
        let start = period(now, state.studio.period);
        let mut out = Self::default();
        let (mut artists, mut styles, mut providers) =
            (HashMap::new(), HashMap::new(), HashMap::new());
        let mut distinct = HashSet::new();
        let mut days = HashSet::new();
        let mut top = HashMap::<Key, (usize, Pick)>::new();
        for (row, t) in state.listening_log() {
            let Some(time) = i64::try_from(row.played_at)
                .ok()
                .and_then(|t| Local.timestamp_opt(t, 0).single())
            else {
                continue;
            };
            if time.date_naive() < start || time > now {
                continue;
            }
            let k = key(&row.title, &row.artist);
            out.count += 1;
            out.completed += usize::from(row.complete);
            if let Some(seconds) = row.heard.filter(|s| s.is_finite() && *s >= 0.) {
                out.seconds += seconds;
            } else {
                out.unknown += 1;
            }
            days.insert(time.date_naive());
            distinct.insert(k.clone());
            out.hours[time.hour() as usize] += 1;
            add(&mut artists, &row.artist);
            add(
                &mut providers,
                match t {
                    QueueTrack::Local(..) => crate::i18n::text("本地", "Local"),
                    QueueTrack::Online(song) => short(&song.provider),
                },
            );
            if let Some(item) = state.pick(t) {
                add(&mut styles, &item.genre);
                top.entry(k).or_insert((0, item)).0 += 1;
            }
        }
        out.dates = days.len();
        out.unique = distinct.len();
        out.artists = leaders(artists);
        out.styles = leaders(styles);
        out.providers = leaders(providers);
        if let Some(first) = days.iter().min() {
            out.earliest = Some(first.format(t("%m.%d", "%b %-d")).to_string());
        }
        let mut top = top.into_values().collect::<Vec<_>>();
        top.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| a.1.title.cmp(&b.1.title))
                .then_with(|| a.1.artist.cmp(&b.1.artist))
        });
        out.top = top
            .into_iter()
            .take(10)
            .map(|(n, mut p)| {
                p.reason = if n == 1 { t("播放 1 次", "1 play").into() } else { crate::ui_format!("播放 {n} 次", "{n} plays") };
                p
            })
            .collect();
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn range_is_inclusive_of_today_and_correct_across_year_start() {
        let reference = Local
            .with_ymd_and_hms(2026, 1, 3, 2, 17, 26)
            .single()
            .unwrap();
        assert_eq!(period(reference, 0).to_string(), "2025-12-28");
        assert_eq!(period(reference, 1).to_string(), "2025-12-05");
        assert_eq!(period(reference, 2).to_string(), "2025-01-04");
    }
}

//! Shared, local tag vocabulary. Track rows store small IDs, so filtering,
//! recommendation scoring and pointer motion do not repeatedly parse metadata.
mod automatic;
use super::*;
use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
use std::io::{self, Write};
use std::sync::Arc;

const MAX_PERSONAL: usize = 8;
const MAX_TAG_LENGTH: usize = 24;
const MAX_METADATA: usize = 24;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Source {
    Personal,
    Album,
    File,
    Inferred,
    Estimate,
    Acoustic,
    Decade,
}

impl Source {
    pub(super) fn is_auto(self) -> bool {
        matches!(
            self,
            Self::Inferred | Self::Estimate | Self::Acoustic | Self::Decade
        )
    }

    pub(super) fn weight(self) -> f32 {
        match self {
            Self::Personal => 1.0,
            Self::Album => 0.86,
            Self::File => 0.72,
            Self::Inferred => 0.51,
            Self::Estimate => 0.43,
            Self::Acoustic => 0.36,
            Self::Decade => 0.12,
        }
    }
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Personal => t("我的标签", "My tags"),
            Self::Album => t("专辑", "Album"),
            Self::File => t("文件", "File"),
            Self::Inferred => t("文字推断", "Text clues"),
            Self::Estimate => t("模型推断", "Model estimate"),
            Self::Acoustic => t("声音分析", "Audio analysis"),
            Self::Decade => t("年代线索", "Decade clues"),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Mark {
    pub id: usize,
    pub source: Source,
}

#[derive(Clone)]
pub(in crate::hub) struct Tag {
    pub(in crate::hub) key: String,
    pub(super) title: String,
    pub(super) en: Option<&'static str>,
    pub(super) color: usize,
    pub(super) count: usize,
}

impl Tag {
    pub(in crate::hub) fn label(&self) -> &str {
        if crate::i18n::wide() {
            self.en.map(|en| t("", en)).unwrap_or(&self.title)
        } else {
            &self.title
        }
    }

    fn from_raw(raw: &str) -> Option<Self> {
        Self::parse(raw, true)
    }

    fn parse(raw: &str, allow_custom: bool) -> Option<Self> {
        if raw.len() > 1024 {
            return None;
        }
        let name = raw.split_whitespace().collect::<Vec<_>>().join(" ");
        if name.is_empty() || name.chars().count() > 64 || name.chars().any(char::is_control) {
            return None;
        }
        let lower = name.to_lowercase();
        let compact = lower.replace([' ', '-', '_', '‐', '‑', '　'], "");
        // A language or artist is never evidence of genre. Free text stays
        // searchable in its own spelling, but cannot create inferred genres.
        let (zh, en, color) = match compact.as_str() {
            "" | "other" | "others" | "unknown" | "unknowngenre" | "none" | "null" | "n/a"
            | "未分类" | "未知" | "未知流派" | "其它" | "其他" | "未标注" | "untagged"
            | "タグなし" | "ohnetags" | "更多标签" | "moretags" | "その他のタグ"
            | "weiteretags" => return None,
            "pop" | "ポップ" | "popmusik" | "popmusic" | "流行" | "流行乐" | "流行音乐" => {
                ("流行", "Pop", 0)
            }
            "cpop" | "中華圏ポップ" | "华语流行" | "華語流行" => {
                ("华语流行", "C-Pop", 0)
            }
            "mandopop" | "マンドポップ" | "国语流行" | "國語流行" => {
                ("国语流行", "Mandopop", 0)
            }
            "cantopop" | "広東語ポップ" | "粤语流行" | "粵語流行" => {
                ("粤语流行", "Cantopop", 0)
            }
            "jpop" | "日语流行" | "日本流行" => ("日语流行", "J-Pop", 0),
            "kpop" | "韩语流行" | "韩国流行" => ("韩语流行", "K-Pop", 0),
            "citypop" | "シティポップ" | "都市流行" | "城市流行" => {
                ("都市流行", "City Pop", 0)
            }
            "progressiverock" | "progrock" | "プログレッシブロック" | "前卫摇滚" => {
                ("前卫摇滚", "Progressive Rock", 3)
            }
            "rock" | "ロック" | "rockmusik" | "rockmusic" | "rock&roll" | "rock'n'roll"
            | "摇滚" | "搖滾" | "摇滚乐" => ("摇滚", "Rock", 3),
            "indierock" | "インディーロック" | "独立摇滚" => {
                ("独立摇滚", "Indie Rock", 3)
            }
            "alternativerock" | "オルタナティブロック" | "另类摇滚" => {
                ("另类摇滚", "Alternative Rock", 3)
            }
            "indie" | "インディー" | "独立" | "独立音乐" => ("独立音乐", "Indie", 0),
            "metal" | "メタル" | "金属" | "金属乐" => ("金属", "Metal", 3),
            "punk" | "パンク" | "朋克" => ("朋克", "Punk", 3),
            "electronic" | "電子音楽" | "elektronischemusik" | "elektronik" | "electronica"
            | "electronicmusic" | "电音" | "电子乐" | "电子音乐" | "电子" => {
                ("电子", "Electronic", 4)
            }
            "edm" | "电子舞曲" => ("电子舞曲", "EDM", 4),
            "dance" | "ダンス" | "舞曲" => ("舞曲", "Dance", 4),
            "ambient" | "アンビエント" | "氛围" | "氛围音乐" => ("氛围", "Ambient", 1),
            "hiphop" | "ヒップホップ" | "嘻哈" | "嘻哈音乐" => ("嘻哈", "Hip-Hop", 3),
            "rap" | "ラップ" | "说唱" | "饶舌" => ("说唱", "Rap", 3),
            "r&b" | "rnb" | "rhythmandblues" | "节奏布鲁斯" | "节奏蓝调" => {
                ("节奏蓝调", "R&B", 4)
            }
            "soul" | "ソウル" | "灵魂乐" => ("灵魂乐", "Soul", 4),
            "jazz" | "ジャズ" | "爵士" | "爵士乐" | "爵士樂" => ("爵士", "Jazz", 2),
            "blues" | "ブルース" | "蓝调" | "布鲁斯" => ("蓝调", "Blues", 1),
            "classical" | "クラシック" | "klassik" | "klassischemusik" | "classicalmusic"
            | "古典" | "古典乐" | "古典音乐" => ("古典", "Classical", 1),
            "instrumental"
            | "インストゥルメンタル"
            | "instrumentalmusik"
            | "instrumentalstück"
            | "器乐"
            | "纯音乐" => ("纯音乐", "Instrumental", 1),
            "soundtrack"
            | "サウンドトラック"
            | "ost"
            | "originalsoundtrack"
            | "原声"
            | "原声带"
            | "影视原声" => ("原声", "Soundtrack", 2),
            "anime" | "动漫" | "アニメ" => ("动漫", "Anime", 4),
            "folk" | "フォーク" | "民谣" | "民謠" => ("民谣", "Folk", 0),
            "country" | "カントリー" | "乡村音乐" | "乡村" => ("乡村", "Country", 2),
            "acoustic" | "アコースティック" | "akustik" | "不插电" => {
                ("不插电", "Acoustic", 0)
            }
            "lofi" | "ローファイ" | "低保真" => ("低保真", "Lo-Fi", 1),
            _ => {
                if let Some(label) = automatic::canonical(&compact) {
                    label
                } else {
                    if !allow_custom {
                        return None;
                    }
                    let color = stable_id(&lower) as usize % 5;
                    return Some(Self {
                        key: lower,
                        title: name,
                        en: None,
                        color,
                        count: 0,
                    });
                }
            }
        };
        Some(Self {
            key: en.to_ascii_lowercase(),
            title: zh.to_owned(),
            en: Some(en),
            color,
            count: 0,
        })
    }
}

pub(super) fn stable_id(text: &str) -> u64 {
    // Domain separated from acoustic recording IDs and online snapshots.
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    hash.update(b"forma:atlas:tag:");
    hash.update(text.as_bytes());
    u64::from_le_bytes(hash.finalize()[..8].try_into().unwrap()).max(1)
}

fn split(raw: &str) -> impl Iterator<Item = &str> {
    raw.split([',', '，', ';', '；', '、', '|', '｜', '/', '／', '\0', '\n'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn parse_personal(raw: &str) -> Result<Vec<String>, &'static str> {
    let mut entries = Vec::new();
    let mut keys = BTreeSet::new();
    for part in split(raw) {
        let name = part.split_whitespace().collect::<Vec<_>>().join(" ");
        if name.chars().count() > MAX_TAG_LENGTH {
            return Err(t(
                "每个标签最多 24 个字",
                "Each tag can have up to 24 characters",
            ));
        }
        let tag = Tag::from_raw(&name).ok_or(t(
            "请用具体的标签名，或留空以清除",
            "Give tags a name or leave blank to clear",
        ))?;
        if keys.insert(tag.key) {
            entries.push(name);
        }
        if entries.len() > MAX_PERSONAL {
            return Err(t(
                "每首歌最多 8 个自定义标签",
                "Use up to 8 personal tags per track",
            ));
        }
    }
    Ok(entries)
}

// Map workers retain immutable snapshots. Updating a few tracks must not
// duplicate every row or invalidate ids in an already running recommendation.
const PAGE: usize = 32;

#[derive(Default, Clone)]
pub(super) struct Rows {
    pages: Vec<Arc<Vec<Vec<Mark>>>>,
    len: usize,
}

impl Rows {
    pub(super) fn len(&self) -> usize {
        self.len
    }

    pub(super) fn iter(&self) -> impl Iterator<Item = &Vec<Mark>> {
        self.pages.iter().flat_map(|page| page.iter())
    }

    fn get(&self, i: usize) -> Option<&Vec<Mark>> {
        self.pages.get(i / PAGE)?.get(i % PAGE)
    }

    fn push(&mut self, row: Vec<Mark>) {
        if self.len.is_multiple_of(PAGE) {
            self.pages.push(Arc::new(Vec::with_capacity(PAGE)));
        }
        Arc::make_mut(self.pages.last_mut().unwrap()).push(row);
        self.len += 1;
    }

    fn get_mut(&mut self, i: usize) -> &mut Vec<Mark> {
        &mut Arc::make_mut(&mut self.pages[i / PAGE])[i % PAGE]
    }
}

#[derive(Default, Clone)]
pub(in crate::hub) struct Index {
    pub(super) rows: Rows,
    pub(in crate::hub) tags: Vec<Tag>,
    pub(super) order: Vec<usize>,
    pub(super) untagged: usize,
    by_key: Arc<HashMap<String, usize>>,
    spellings: HashMap<String, usize>,
    manual_tracks: usize,
    auto_marks: usize,
    catalog: Arc<()>,
}

impl Index {
    pub(super) fn same_catalog(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.catalog, &other.catalog)
    }

    pub(super) fn manual_count(&self) -> usize {
        self.manual_tracks
    }

    pub(super) fn has_auto(&self) -> bool {
        self.auto_marks > 0
    }

    fn add(&mut self, row: &mut Vec<Mark>, raw: &str, source: Source) {
        let id = if let Some(&id) = self.spellings.get(raw) {
            id
        } else {
            let Some(tag) = Tag::from_raw(raw) else {
                return;
            };
            let id = if let Some(&id) = self.by_key.get(&tag.key) {
                id
            } else {
                let id = self.tags.len();
                Arc::make_mut(&mut self.by_key).insert(tag.key.clone(), id);
                self.tags.push(tag);
                id
            };
            self.spellings.insert(raw.to_owned(), id);
            id
        };
        if !row.iter().any(|m| m.id == id) {
            self.tags[id].count += 1;
            self.auto_marks += usize::from(source.is_auto());
            row.push(Mark { id, source });
        }
    }

    pub(super) fn push(
        &mut self,
        personal: &[String],
        album: Option<&str>,
        embedded: Option<&str>,
    ) {
        let mut row = Vec::<Mark>::new();
        for (raw, source) in personal
            .iter()
            .map(|s| (s.as_str(), Source::Personal))
            .chain(
                album
                    .into_iter()
                    .filter(|s| !s.trim().eq_ignore_ascii_case("n/a"))
                    .flat_map(split)
                    .take(MAX_METADATA)
                    .map(|s| (s, Source::Album)),
            )
            .chain(
                embedded
                    .into_iter()
                    .filter(|s| !s.trim().eq_ignore_ascii_case("n/a"))
                    .flat_map(split)
                    .take(MAX_METADATA)
                    .map(|s| (s, Source::File)),
            )
        {
            if source == Source::Personal || !automatic::generic(raw) {
                self.add(&mut row, raw, source);
            }
        }
        self.manual_tracks += usize::from(!row.is_empty());
        self.untagged += usize::from(row.is_empty());
        self.rows.push(row);
    }

    pub(super) fn push_inferred(&mut self, names: &[String]) {
        let mut row = Vec::new();
        for name in names {
            self.add(&mut row, name, Source::Inferred);
        }
        self.untagged += usize::from(row.is_empty());
        self.rows.push(row);
    }

    fn add_clues(&mut self, song: usize, clues: automatic::Clues) {
        let mut row = std::mem::take(self.rows.get_mut(song));
        let empty = row.is_empty();
        let classified = row.iter().any(|m| {
            let tag = &self.tags[m.id];
            tag.en.is_some_and(automatic::genre)
                || (tag.en.is_none() && matches!(m.source, Source::Album | Source::File))
        });
        for label in clues.labels {
            if !classified || !automatic::genre(label) {
                self.add(&mut row, label, Source::Inferred);
            }
        }
        if let Some(era) = clues.decade
            && !row.iter().any(|m| automatic::is_decade(self.tags[m.id].en))
        {
            self.add(&mut row, era, Source::Decade);
        }
        self.untagged -= usize::from(empty && !row.is_empty());
        *self.rows.get_mut(song) = row;
    }

    fn predictions(&self, song: usize, sonic: &crate::sonic::Index) -> Vec<&'static str> {
        let Some(estimate) = sonic.estimate(song) else {
            return Vec::new();
        };
        let row = self.row(song);
        estimate
            .labels()
            .filter(|&candidate| {
                !row.iter().any(|m| {
                    if matches!(m.source, Source::Estimate | Source::Acoustic) {
                        return false;
                    }
                    let tag = &self.tags[m.id];
                    if let Some(label) = tag.en {
                        label == candidate
                            || automatic::same_axis(label, candidate)
                            || (automatic::genre(candidate) && automatic::genre(label))
                    } else {
                        matches!(m.source, Source::Album | Source::File)
                            && automatic::genre(candidate)
                    }
                })
            })
            .collect()
    }

    fn apply_sound(&mut self, song: usize, labels: &[&str], predictions: &[&str]) {
        let mut row = std::mem::take(self.rows.get_mut(song));
        self.untagged -= usize::from(row.is_empty());
        row.retain(|m| {
            if matches!(m.source, Source::Acoustic | Source::Estimate) {
                self.tags[m.id].count -= 1;
                self.auto_marks -= 1;
                false
            } else {
                true
            }
        });
        let era = row
            .last()
            .is_some_and(|m| m.source == Source::Decade)
            .then(|| row.pop().unwrap());
        for label in predictions {
            self.add(&mut row, label, Source::Estimate);
        }
        for label in labels {
            self.add(&mut row, label, Source::Acoustic);
        }
        row.extend(era);
        self.untagged += usize::from(row.is_empty());
        *self.rows.get_mut(song) = row;
    }

    fn sound_labels(&self, song: usize, profile: Profile) -> Vec<&'static str> {
        let mut labels = automatic::sound(profile);
        // A correction to a given axis (for example tempo) suppresses
        // alternatives on that axis, without hiding unrelated sonic clues.
        for m in self
            .row(song)
            .iter()
            .filter(|m| !matches!(m.source, Source::Acoustic | Source::Estimate))
        {
            if let Some(en) = self.tags[m.id].en {
                labels.retain(|&candidate| !automatic::same_axis(en, candidate));
            }
        }
        labels
    }

    pub(super) fn finish(&mut self) {
        self.spellings = HashMap::new();
        self.order = (0..self.tags.len())
            .filter(|&i| self.tags[i].count > 0)
            .collect();
        self.order.sort_unstable_by_key(|&i| {
            let tag = &self.tags[i];
            (
                automatic::strip_rank(tag.en),
                std::cmp::Reverse(tag.count),
                &tag.key,
            )
        });
    }

    pub(in crate::hub) fn id(&self, name: &str) -> Option<usize> {
        if let Some(&id) = self.by_key.get(name) {
            return Some(id);
        }
        let tag = Tag::from_raw(name)?;
        self.by_key.get(&tag.key).copied()
    }

    pub(in crate::hub) fn contains(&self, song: usize, id: usize) -> bool {
        self.row(song).iter().any(|m| m.id == id)
    }

    pub(super) fn row(&self, song: usize) -> &[Mark] {
        self.rows.get(song).map_or(&[], Vec::as_slice)
    }

    pub(super) fn labels(&self, song: usize, limit: usize) -> String {
        self.format_labels(song, limit, false)
    }

    pub(super) fn automatic_labels(&self, song: usize, limit: usize) -> String {
        self.format_labels(song, limit, true)
    }

    fn format_labels(&self, song: usize, limit: usize, automatic: bool) -> String {
        self.row(song)
            .iter()
            .filter(|m| !automatic || m.source.is_auto())
            .take(limit)
            .map(|m| self.tags[m.id].label())
            .collect::<Vec<_>>()
            .join(" · ")
    }

    // Prefer an explicit genre correction. A free-form personal note like
    // "night drive" should not hide a known file genre on the overview.
    pub(super) fn primary(&self, song: usize) -> Option<usize> {
        let row = self.row(song);
        row.iter()
            .find(|m| {
                let genre = self.tags[m.id].en;
                !m.source.is_auto()
                    && (genre.is_some_and(automatic::genre)
                        || (genre.is_none() && m.source != Source::Personal))
            })
            .or_else(|| row.iter().find(|m| m.source == Source::Personal))
            .or_else(|| {
                row.iter()
                    .find(|m| self.tags[m.id].en.is_some_and(automatic::genre))
            })
            .or_else(|| {
                row.iter()
                    .find(|m| !automatic::is_decade(self.tags[m.id].en))
            })
            .map(|m| m.id)
    }

    pub(super) fn scope(&self, selected: &[String], any: bool) -> Option<Arc<Vec<usize>>> {
        if selected.is_empty() {
            return None;
        }
        let ids: Vec<_> = selected
            .iter()
            .map(|key| self.by_key.get(key).copied())
            .collect();
        let matches = self
            .rows
            .iter()
            .enumerate()
            .filter_map(|(i, row)| {
                let hit = |(key, id): (&String, &Option<usize>)| {
                    if key.is_empty() {
                        row.is_empty()
                    } else {
                        id.is_some_and(|id| self.contains(i, id))
                    }
                };
                let mut pairs = selected.iter().zip(&ids);
                (if any { pairs.any(hit) } else { pairs.all(hit) }).then_some(i)
            })
            .collect();
        Some(Arc::new(matches))
    }
}

fn track_key(track: &forma_library::Track) -> String {
    let key = forma_library::TrackKey::from_track(track);
    let mut path = key.path;
    if let Some(start) = key.cue_start {
        path.push('\0');
        path.push_str(&((start * 1000.).round() as i64).to_string());
    }
    path
}

type PersonalRows = BTreeMap<String, Vec<String>>;

#[derive(Default)]
struct Personal {
    path: Option<PathBuf>,
    rows: PersonalRows,
    unreadable: bool,
}

impl Personal {
    fn read(path: Option<PathBuf>) -> Self {
        let mut store = Self {
            path,
            ..Default::default()
        };
        if let Some(path) = &store.path {
            match std::fs::read(path) {
                Ok(data) => match serde_json::from_slice::<PersonalRows>(&data) {
                    // Newly recognised synonyms may have been two valid,
                    // separate personal labels in an older library. Validate
                    // each stored value, then deduplicate only in the index.
                    Ok(rows)
                        if rows.values().all(|tags| {
                            tags.len() <= MAX_PERSONAL
                                && tags.iter().all(|tag| {
                                    parse_personal(tag).is_ok_and(|parsed| {
                                        parsed.as_slice() == std::slice::from_ref(tag)
                                    })
                                })
                        }) =>
                    {
                        store.rows = rows
                    }
                    _ => store.unreadable = true,
                },
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(_) => store.unreadable = true,
            }
        }
        store
    }

    fn save(&mut self, key: String, raw: &str) -> Result<(), &'static str> {
        if self.unreadable {
            return Err(t(
                "标签文件无法读取，已保留原文件",
                "Cannot load tags. Original file preserved.",
            ));
        }
        let Some(path) = &self.path else {
            return Err(t(
                "配置目录不可用，标签未保存",
                "Profile unavailable. Tags were not saved.",
            ));
        };
        let values = parse_personal(raw)?;
        let mut next = self.rows.clone();
        if values.is_empty() {
            next.remove(&key);
        } else {
            next.insert(key, values);
        }
        let write = || -> io::Result<()> {
            let dir = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
            std::fs::create_dir_all(dir)?;
            let mut temp = tempfile::NamedTempFile::new_in(dir)?;
            serde_json::to_writer(&mut temp, &next)?;
            temp.flush()?;
            temp.as_file().sync_all()?;
            temp.persist(path).map_err(|e| e.error)?;
            Ok(())
        };
        write().map_err(|_| {
            t(
                "无法保存标签，请检查目录权限",
                "Could not save tags. Check folder permissions.",
            )
        })?;
        self.rows = next;
        Ok(())
    }
}

#[derive(Default)]
pub(super) struct Library {
    personal: OnceCell<Personal>,
    index: RefCell<Option<Snapshot>>,
}

struct Snapshot {
    revision: u64,
    // File tag edits refresh the shelf without resetting the acoustic index.
    shelf: std::sync::Weak<Vec<crate::hub::AlbumGroup>>,
    tags: Arc<Index>,
    analyzed: usize,
    changed: BTreeSet<usize>,
}

impl Snapshot {
    fn update_sound(&mut self, sonic: &crate::sonic::Index) {
        let ready = sonic.indices();
        let count = ready.len();
        let next = match self.analyzed {
            0 => 1,
            1..=3 => 4,
            4..=11 => 12,
            n => (n / 24 + 1) * 24,
        };
        if self.changed.is_empty()
            && (count == self.analyzed || (count < next && sonic.pending() != 0 && !sonic.paused()))
        {
            return;
        }
        let mut updated = false;
        for &song in ready[self.analyzed.min(count)..]
            .iter()
            .chain(self.changed.iter())
        {
            if song >= self.tags.rows.len() {
                continue;
            }
            let labels = sonic
                .profile(song)
                .map(|p| self.tags.sound_labels(song, p))
                .unwrap_or_default();
            let predictions = self.tags.predictions(song, sonic);
            let unchanged = |source, names: &[&str]| {
                self.tags
                    .row(song)
                    .iter()
                    .filter(|m| m.source == source)
                    .filter_map(|m| self.tags.tags[m.id].en)
                    .eq(names.iter().copied())
            };
            if unchanged(Source::Acoustic, &labels) && unchanged(Source::Estimate, &predictions) {
                continue;
            }
            Arc::make_mut(&mut self.tags).apply_sound(song, &labels, &predictions);
            updated = true;
        }
        self.changed.clear();
        self.analyzed = count;
        if updated {
            Arc::make_mut(&mut self.tags).finish();
        }
    }
}

impl Library {
    fn personal(&self) -> &Personal {
        self.personal.get_or_init(|| {
            Personal::read(
                crate::state::app_profile_dir().map(|dir| dir.join("atlas-tags-v1.json")),
            )
        })
    }

    pub(super) fn values(&self, track: &forma_library::Track) -> String {
        self.personal()
            .rows
            .get(&track_key(track))
            .map(|labels| labels.join(", "))
            .unwrap_or_default()
    }

    pub(super) fn save(
        &mut self,
        track: &forma_library::Track,
        raw: &str,
    ) -> Result<(), &'static str> {
        self.personal();
        self.personal
            .get_mut()
            .unwrap()
            .save(track_key(track), raw)?;
        *self.index.get_mut() = None;
        Ok(())
    }
}

impl AppState {
    pub(crate) fn atlas_profile_changed(&mut self, index: usize) {
        if let Some(snapshot) = self.atlas.tags.index.get_mut() {
            snapshot.changed.insert(index);
        }
    }

    pub(in crate::hub) fn atlas_tags(&self) -> Arc<Index> {
        let library = &self.atlas.tags;
        let rev = self.album_info_revision();
        if let Some(snapshot) = library.index.borrow_mut().as_mut()
            && snapshot.revision == rev
            && snapshot.shelf.as_ptr() == Arc::as_ptr(&self.album_shelf)
            && snapshot.tags.rows.len() == self.tracks.len()
        {
            snapshot.update_sound(&self.sonic);
            return snapshot.tags.clone();
        }
        let stored = &library.personal().rows;
        let mut index = Index::default();
        index.rows.pages.reserve(self.tracks.len().div_ceil(PAGE));
        let mut clues = automatic::Metadata::default();
        for (i, track) in self.tracks.iter().enumerate() {
            let file = track.genre.as_deref();
            let album = self.effective_genre(i).filter(|s| Some(*s) != file);
            let custom = (!stored.is_empty())
                .then(|| stored.get(&track_key(track)))
                .flatten();
            index.push(custom.map_or(&[], Vec::as_slice), album, file);
            index.add_clues(i, clues.for_track(track, &self.library_dirs));
            let labels = self
                .sonic
                .profile(i)
                .map(|p| index.sound_labels(i, p))
                .unwrap_or_default();
            let predictions = index.predictions(i, &self.sonic);
            if !labels.is_empty() || !predictions.is_empty() {
                index.apply_sound(i, &labels, &predictions);
            }
        }
        index.finish();
        let index = Arc::new(index);
        *library.index.borrow_mut() = Some(Snapshot {
            revision: rev,
            shelf: Arc::downgrade(&self.album_shelf),
            tags: index.clone(),
            analyzed: self.sonic.indices().len(),
            changed: BTreeSet::new(),
        });
        index
    }
}

pub(super) fn metadata_tags(title: &str, album: &str) -> Vec<String> {
    automatic::metadata_tags(title, album)
}

pub(super) fn is_genre(name: &str) -> bool {
    Tag::parse(name, false)
        .and_then(|tag| tag.en)
        .is_some_and(automatic::genre)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_clues_are_selective_and_keep_genres_ahead_of_versions() {
        assert_eq!(
            metadata_tags("Yesterday (Live)", "Rain Original Soundtrack"),
            ["Soundtrack", "Live"]
        );
        assert_eq!(metadata_tags("夜曲（Piano Version）", "独奏"), ["Piano"]);
        assert_eq!(
            metadata_tags("Allegro", "Piano Concerto No. 2"),
            ["Classical", "Piano"]
        );
        assert!(metadata_tags("Live Forever", "Piano Man").is_empty());
        assert!(metadata_tags("The Host", "1989").is_empty());
        assert!(is_genre("拉丁音乐"));
        assert!(!is_genre("夜跑") && !is_genre("Remix") && !is_genre("Mid-tempo"));
    }

    #[test]
    fn partial_analysis_updates_only_the_affected_page_and_keeps_manual_corrections() {
        let mut index = Index::default();
        index.push(&["爵士".into(), "慢速".into()], None, None);
        index.add_clues(
            0,
            automatic::Clues {
                labels: vec!["Rock", "Live"],
                decade: None,
            },
        );
        for _ in 1..=PAGE {
            index.push(&[], None, Some("Unknown"));
        }
        index.add_clues(
            1,
            automatic::Clues {
                labels: Vec::new(),
                decade: Some("1990s"),
            },
        );
        index.finish();
        let previous = Arc::new(index);
        let mut snapshot = Snapshot {
            revision: 0,
            shelf: std::sync::Weak::new(),
            tags: previous.clone(),
            analyzed: 0,
            changed: BTreeSet::new(),
        };
        let mut sonic = crate::sonic::Index::default();
        let p = Profile {
            energy: 0.67,
            attacks: 0.59,
            pulse: 0.88,
            bass: 0.48,
            brightness: 0.12,
            bpm: 160.,
            dynamics: 0.25,
            ..Default::default()
        };
        sonic.insert_profile(0, p);
        sonic.insert_profile(1, p);
        snapshot.update_sound(&sonic);
        let current = snapshot.tags.clone();
        assert!(current.same_catalog(&previous));
        assert!(Arc::ptr_eq(&current.rows.pages[1], &previous.rows.pages[1]));
        assert_eq!(current.manual_count(), 1);
        assert_eq!(current.primary(0), current.id("Jazz"));
        assert!(current.id("Rock").is_none());
        assert!(current.contains(0, current.id("现场").unwrap()));
        assert!(!current.contains(0, current.id("Fast tempo").unwrap()));
        assert_eq!(current.primary(1), current.id("律动强劲"));
        assert!(current.contains(1, current.id("1990s").unwrap()));
        assert!(current.row(2).is_empty());
        assert_eq!(
            current
                .scope(&["fast tempo".into()], false)
                .unwrap()
                .as_slice(),
            &[1]
        );
        snapshot.update_sound(&sonic);
        assert!(Arc::ptr_eq(&current, &snapshot.tags));
        sonic.insert_profile(
            1,
            Profile {
                bpm: 78.,
                attacks: 0.12,
                pulse: 0.22,
                ..p
            },
        );
        snapshot.changed.insert(1);
        snapshot.update_sound(&sonic);
        assert!(snapshot.tags.contains(1, current.id("Slow tempo").unwrap()));
        assert!(!snapshot.tags.contains(1, current.id("Fast tempo").unwrap()));
        assert!(current.contains(1, current.id("Fast tempo").unwrap()));
    }

    #[test]
    fn profile_statistics_never_create_a_genre_or_a_missing_tempo() {
        let p = Profile {
            energy: 0.4,
            attacks: 0.1,
            bass: 0.33,
            brightness: 0.06,
            ..Default::default()
        };
        let labels = automatic::sound(p);
        assert!(labels.contains(&"Relaxed flow"));
        assert!(
            labels
                .iter()
                .all(|name| !is_genre(name) && !name.contains("tempo"))
        );
        assert!(automatic::sound(Profile::default()).is_empty());
        assert!(automatic::sound(Profile { bpm: f32::NAN, ..p }).is_empty());
    }

    #[test]
    fn priority_aliases_and_filters_share_one_vocabulary() {
        let mut x = Index::default();
        x.push(
            &["夜跑".into(), "JAZZ".into()],
            Some("Pop / 摇滚"),
            Some("爵士;Rock，R&B"),
        );
        x.push(&[], None, Some("流行音乐 | hip hop"));
        x.push(&[], None, Some("Unknown"));
        x.finish();
        assert_eq!(x.row(0).len(), 5);
        assert_eq!(x.primary(0), x.id("爵士乐"));
        assert_eq!(x.row(0)[1].source, Source::Personal);
        assert_eq!(x.id("流行乐"), x.id("pOp"));
        assert_eq!(x.id("爵士"), x.id("ジャズ"));
        assert_eq!(x.id("rockmusik"), x.id("ロック"));
        assert_eq!(x.id("hip-hop"), x.id("嘻哈"));
        let filters = ["pop".to_owned(), "jazz".to_owned()];
        assert_eq!(x.scope(&filters, false).unwrap().as_slice(), &[0]);
        assert_eq!(x.scope(&filters, true).unwrap().as_slice(), &[0, 1]);
        assert_eq!(x.scope(&[String::new()], false).unwrap().as_slice(), &[2]);
        assert_eq!(x.scope(&["gone".into()], false).unwrap().len(), 0);
        assert!(x.scope(&[], false).is_none());
    }

    #[test]
    fn editing_is_atomic_and_cue_zero_is_not_a_whole_file() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("tags.json");
        let mut tags = Personal::read(Some(path.clone()));
        tags.save("a".into(), "Pop；流行 / 夜跑,  夜跑 ").unwrap();
        tags.save("a\x000".into(), "Jazz").unwrap();
        let mut tags = Personal::read(Some(path.clone()));
        assert_eq!(tags.rows["a"], ["Pop", "夜跑"]);
        assert_eq!(tags.rows["a\x000"], ["Jazz"]);
        assert!(tags.save("a".into(), &"风".repeat(25)).is_err());
        tags.save("a".into(), "").unwrap();
        assert!(!Personal::read(Some(path.clone())).rows.contains_key("a"));
        std::fs::write(&path, r#"{"old":["现场","Live"]}"#).unwrap();
        assert_eq!(
            Personal::read(Some(path.clone())).rows["old"],
            ["现场", "Live"]
        );
        std::fs::write(&path, b"{broken").unwrap();
        let mut tags = Personal::read(Some(path.clone()));
        assert!(tags.save("a".into(), "Rock").is_err());
        assert_eq!(std::fs::read(path).unwrap(), b"{broken");
    }
}

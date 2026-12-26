//! Deterministic local evidence. Text can identify a musical category, while
//! recording statistics describe how the music sounds. Neither edits a file.
use super::{Profile, Tag};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub(super) fn canonical(key: &str) -> Option<(&'static str, &'static str, usize)> {
    Some(match key {
        "live" | "liveversion" | "现场" | "现场版" | "現場版" | "ライブ" => {
            ("现场", "Live", 3)
        }
        "remix" | "混音" | "混音版" | "リミックス" => ("混音", "Remix", 4),
        "remastered" | "remaster" | "重制" | "重制版" | "重製版" => {
            ("重制版", "Remastered", 2)
        }
        "cover" | "翻唱" | "翻唱版" | "カバー" => ("翻唱", "Cover", 0),
        "radioedit" | "电台版" => ("电台版", "Radio edit", 0),
        "extendedmix" | "加长混音" => ("加长混音", "Extended mix", 4),
        "demo" | "小样" | "试听小样" => ("小样", "Demo", 2),
        "karaoke" | "伴奏" | "伴奏版" | "offvocal" | "カラオケ" => ("伴奏", "Karaoke", 1),
        "acappella" | "acapella" | "清唱" | "无伴奏人声" => ("无伴奏人声", "A cappella", 1),
        "piano" | "pianosolo" | "钢琴" | "钢琴曲" | "鋼琴" | "ピアノ" | "klavier" => {
            ("钢琴", "Piano", 1)
        }
        "orchestral" | "orchestra" | "管弦乐" | "管弦樂" | "オーケストラ" => {
            ("管弦乐", "Orchestral", 2)
        }
        "unplugged" | "acousticversion" | "原声吉他" => ("不插电", "Acoustic", 0),
        "instrumentalversion" | "inst." | "inst" | "純音樂" | "纯音乐版" => {
            ("纯音乐", "Instrumental", 1)
        }
        "o.s.t." | "o.s.t" | "原聲帶" | "影视原声带" | "电影原声" | "游戏原声" => {
            ("原声", "Soundtrack", 2)
        }
        "国风" | "古风" | "古風" | "國風" | "chinesestyle" => ("国风", "Chinese style", 2),
        "newage" | "新世纪" | "新时代音乐" => ("新世纪", "New Age", 1),
        "postrock" | "后摇" | "后摇滚" => ("后摇", "Post-Rock", 3),
        "alternative" | "另类" | "另类音乐" | "オルタナティブ" => {
            ("另类音乐", "Alternative", 3)
        }
        "classicrock" | "经典摇滚" | "クラシックロック" => {
            ("经典摇滚", "Classic Rock", 3)
        }
        "progressiverock" | "progrock" | "前卫摇滚" | "プログレッシブロック" => {
            ("前卫摇滚", "Progressive Rock", 3)
        }
        "experimental" | "实验" | "实验音乐" | "実験音楽" => {
            ("实验音乐", "Experimental", 4)
        }
        "chill" | "chillout" | "松弛" | "放松" | "チル" => ("松弛", "Chill", 1),
        "mellow" | "柔和" | "メロウ" => ("柔和", "Mellow", 1),
        "guitar" | "吉他" | "ギター" | "gitarre" => ("吉他", "Guitar", 2),
        "party" | "派对" | "パーティー" => ("派对", "Party", 4),
        "easylistening" | "轻音乐" | "イージーリスニング" => {
            ("轻音乐", "Easy listening", 1)
        }
        "melancholy" | "melancholic" | "忧郁" | "忧伤" | "切ない" | "melancholisch" => {
            ("忧郁", "Melancholy", 1)
        }
        "cheerful" | "happy" | "欢快" | "愉快" | "陽気" | "fröhlich" => {
            ("欢快", "Cheerful", 0)
        }
        "hardrock" | "硬摇滚" => ("硬摇滚", "Hard Rock", 3),
        "poprock" | "流行摇滚" => ("流行摇滚", "Pop Rock", 3),
        "indiepop" | "独立流行" => ("独立流行", "Indie Pop", 0),
        "synthpop" | "合成器流行" => ("合成器流行", "Synth-Pop", 4),
        "house" | "浩室" => ("浩室", "House", 4),
        "techno" | "科技舞曲" => ("科技舞曲", "Techno", 4),
        "trance" | "出神舞曲" => ("出神舞曲", "Trance", 4),
        "drum&bass" | "drumandbass" | "dnb" | "鼓打贝斯" => ("鼓打贝斯", "Drum & Bass", 4),
        "reggae" | "雷鬼" => ("雷鬼", "Reggae", 0),
        "funk" | "放克" => ("放克", "Funk", 4),
        "disco" | "迪斯科" => ("迪斯科", "Disco", 4),
        "latin" | "latinmusic" | "拉丁" | "拉丁音乐" => ("拉丁音乐", "Latin music", 0),
        "slowtempo" | "慢速" | "慢节奏" => ("慢速", "Slow tempo", 1),
        "midtempo" | "中速" => ("中速", "Mid-tempo", 0),
        "brisktempo" | "轻快节拍" => ("轻快节拍", "Brisk tempo", 4),
        "fasttempo" | "快速" | "快节奏" => ("快速", "Fast tempo", 3),
        "drivingrhythm" | "律动强劲" => ("律动强劲", "Driving rhythm", 3),
        "relaxedflow" | "舒缓" | "舒缓流动" => ("舒缓", "Relaxed flow", 1),
        "brightandlively" | "明快" => ("明快", "Bright and lively", 0),
        "clearpulse" | "节拍鲜明" => ("节拍鲜明", "Clear pulse", 4),
        "denserhythm" | "节奏密集" => ("节奏密集", "Dense rhythm", 3),
        "sparserhythm" | "节奏疏朗" => ("节奏疏朗", "Sparse rhythm", 1),
        "prominentbass" | "低频突出" | "重低音" => ("低频突出", "Prominent bass", 4),
        "brighttreble" | "高频明亮" => ("高频明亮", "Bright treble", 0),
        "forwardmids" | "中频突出" => ("中频突出", "Forward mids", 2),
        "warmtone" | "音色温润" => ("音色温润", "Warm tone", 2),
        "dynamiccontrasts" | "强弱鲜明" | "大动态" => ("强弱鲜明", "Dynamic contrasts", 3),
        "sustainedenergy" | "持续饱满" => ("持续饱满", "Sustained energy", 4),
        "spaciouspauses" | "留白丰富" => ("留白丰富", "Spacious pauses", 1),
        "1940s" | "1940年代" | "40年代" => ("1940年代", "1940s", 2),
        "1950s" | "1950年代" | "50年代" => ("1950年代", "1950s", 2),
        "1960s" | "1960年代" | "60年代" => ("1960年代", "1960s", 2),
        "1970s" | "1970年代" | "70年代" => ("1970年代", "1970s", 2),
        "1980s" | "1980年代" | "80年代" => ("1980年代", "1980s", 2),
        "1990s" | "1990年代" | "90年代" => ("1990年代", "1990s", 2),
        "2000s" | "2000年代" | "00年代" => ("2000年代", "2000s", 2),
        "2010s" | "2010年代" | "10年代" => ("2010年代", "2010s", 2),
        "2020s" | "2020年代" | "20年代" => ("2020年代", "2020s", 2),
        _ => return None,
    })
}

pub(super) fn generic(raw: &str) -> bool {
    matches!(
        raw.trim().to_ascii_lowercase().as_str(),
        "" | "-"
            | "--"
            | "0"
            | "255"
            | "(255)"
            | "music"
            | "audio"
            | "genre"
            | "no genre"
            | "misc"
            | "miscellaneous"
            | "general"
            | "default"
            | "various"
            | "various artists"
            | "音乐"
            | "歌曲"
            | "默认"
            | "不详"
            | "无"
            | "无流派"
            | "未定义"
            | "未知类型"
    )
}

pub(super) fn is_decade(label: Option<&str>) -> bool {
    label.is_some_and(|name| {
        name.len() == 5 && name.ends_with("0s") && name.as_bytes()[0].is_ascii_digit()
    })
}

fn axis(name: &str) -> u8 {
    match name {
        "Slow tempo" | "Mid-tempo" | "Brisk tempo" | "Fast tempo" => 1,
        "Driving rhythm" | "Relaxed flow" | "Bright and lively" | "Clear pulse"
        | "Dense rhythm" | "Sparse rhythm" => 2,
        "Prominent bass" | "Bright treble" | "Forward mids" | "Warm tone" => 3,
        "Dynamic contrasts" | "Sustained energy" | "Spacious pauses" => 4,
        "Chill" | "Mellow" | "Party" | "Easy listening" | "Melancholy" | "Cheerful" => 5,
        "Guitar" => 6,
        _ => 0,
    }
}

pub(super) fn strip_rank(label: Option<&str>) -> u8 {
    if is_decade(label) {
        return 3;
    }
    match label.map(axis) {
        Some(1) => 2,
        Some(2..=4) => 1,
        _ => 0,
    }
}

pub(super) fn same_axis(a: &str, b: &str) -> bool {
    axis(a) != 0 && axis(a) == axis(b)
}

pub(super) fn genre(label: &str) -> bool {
    axis(label) == 0
        && !is_decade(Some(label))
        && !matches!(
            label,
            "Live"
                | "Remix"
                | "Remastered"
                | "Cover"
                | "Radio edit"
                | "Extended mix"
                | "Demo"
                | "Karaoke"
                | "A cappella"
                | "Piano"
                | "Orchestral"
                | "Acoustic"
                | "Instrumental"
        )
}

// Energy is normalized within the recording. Pulse is the fraction of
// decodable beat windows, not a BPM. Keep these axes distinct and leave a
// marginal feature unlabelled rather than assigning a genre or inventing BPM.
pub(super) fn sound(p: Profile) -> Vec<&'static str> {
    let mut out = Vec::with_capacity(4);
    if !p.valid() || p.quiet >= 0.95 {
        return out;
    }
    let has_bands = p.bass + p.brightness > 0.001 && p.bass + p.brightness <= 1.001;
    let rhythmic = p.pulse >= 0.55 && p.attacks >= 0.28;
    let at_rest = (65.0..=105.).contains(&p.bpm) && p.attacks < 0.39 && p.energy < 0.6;
    if rhythmic && p.attacks >= 0.45 && p.energy >= 0.53 && p.quiet < 0.06 {
        out.push("Driving rhythm");
    } else if has_bands && p.brightness >= 0.15 && rhythmic && p.bpm >= 110. {
        out.push("Bright and lively");
    } else if (at_rest || (p.attacks < 0.21 && p.pulse < 0.42 && p.energy <= 0.55))
        && (p.dynamics > 0.12 || has_bands)
        && p.quiet < 0.12
    {
        out.push("Relaxed flow");
    } else if p.attacks >= 0.51 && p.quiet < 0.10 {
        out.push("Dense rhythm");
    } else if rhythmic {
        out.push("Clear pulse");
    } else if p.attacks < 0.18 && p.pulse < 0.35 && (p.dynamics > 0.0 || has_bands) {
        out.push("Sparse rhythm");
    }

    if p.quiet >= 0.10 && p.dynamics >= 0.30 {
        out.push("Spacious pauses");
    } else if p.dynamics >= 0.49 && p.quiet < 0.10 {
        out.push("Dynamic contrasts");
    } else if p.energy >= 0.68
        && p.dynamics <= 0.28
        && p.quiet < 0.025
        && (p.attacks > 0.0 || has_bands)
    {
        out.push("Sustained energy");
    }
    if has_bands {
        if p.bass >= 0.43 && p.bass > 1.8 * p.brightness {
            out.push("Prominent bass");
        } else if p.brightness >= 0.15 && p.bass < 0.43 {
            out.push("Bright treble");
        } else if p.bass >= 0.29 && p.brightness < 0.108 {
            out.push("Warm tone");
        } else if p.bass + p.brightness <= 0.42 {
            out.push("Forward mids");
        }
    }
    if p.bpm > 0. && p.pulse >= 0.18 {
        out.push(if p.bpm < 90. {
            "Slow tempo"
        } else if p.bpm < 118. {
            "Mid-tempo"
        } else if p.bpm < 148. {
            "Brisk tempo"
        } else {
            "Fast tempo"
        });
    }

    // Within a recording, rank features by how far they extend beyond the
    // evidence threshold. A strong bass signature can outrank a clear beat.
    // Never normalize against the current selection: adding a song or using a
    // different filter should not change another recording's primary label.
    let strength = |label: &str| -> f32 {
        match label {
            "Driving rhythm" => {
                0.29 + 1.6 * (p.attacks - 0.45) + 1.5 * (p.energy - 0.53) + 0.33 * (p.pulse - 0.55)
            }
            "Clear pulse" => 0.19 + 0.51 * (p.pulse - 0.55),
            "Relaxed flow" => 0.60 + (0.39 - p.attacks).max(0.),
            "Bright and lively" => 0.56 + 2. * (p.brightness - 0.15),
            "Dense rhythm" => 0.53 + (p.attacks - 0.51),
            "Sparse rhythm" => 0.5 + (0.18 - p.attacks),
            "Prominent bass" => 0.46 + 3.1 * (p.bass - 0.43) + 0.8 * (0.13 - p.brightness),
            "Bright treble" => 0.48 + 1.8 * (p.brightness - 0.15),
            "Warm tone" => 0.43 + 2. * (0.108 - p.brightness),
            "Forward mids" => 0.43 + (0.42 - p.bass - p.brightness),
            "Dynamic contrasts" => 0.38 + 1.65 * (p.dynamics - 0.49),
            "Spacious pauses" => 0.51 + (p.quiet - 0.10),
            "Sustained energy" => 0.50 + (p.energy - 0.68),
            _ => 0.23 + (p.bpm - 110.).abs().min(75.) / 290.,
        }
    };
    out.sort_by(|a, b| strength(b).total_cmp(&strength(a)));
    out
}

#[derive(Clone, Default)]
pub(super) struct Clues {
    pub(super) labels: Vec<&'static str>,
    pub(super) decade: Option<&'static str>,
}

impl Clues {
    fn add(&mut self, label: &'static str) {
        if is_decade(Some(label)) {
            self.decade.get_or_insert(label);
        } else if !matches!(axis(label), 1..=4)
            && !self.labels.contains(&label)
            && self.labels.len() < 8
        {
            self.labels.push(label);
        }
    }

    fn merge(&mut self, other: &Self, weak: bool) {
        let has_genre = self.labels.iter().any(|s| genre(s));
        for &label in &other.labels {
            if !weak || !has_genre || !genre(label) {
                self.add(label);
            }
        }
        self.decade = self.decade.or(other.decade);
    }

    fn finish(&mut self) {
        self.labels.sort_by_key(|&s| {
            if genre(s) {
                0
            } else if matches!(s, "Piano" | "Orchestral" | "Instrumental") {
                1
            } else {
                2
            }
        });
        self.labels.truncate(4);
    }
}

fn decade(year: i32) -> Option<&'static str> {
    const DECADES: [&str; 9] = [
        "1940s", "1950s", "1960s", "1970s", "1980s", "1990s", "2000s", "2010s", "2020s",
    ];
    if !(1940..2030).contains(&year) {
        return None;
    }
    DECADES.get((year as usize - 1940) / 10).copied()
}

fn published(value: i64) -> Option<&'static str> {
    use chrono::Datelike;
    if (1940..2030).contains(&value) {
        return decade(value as i32);
    }
    // Track::published is Unix milliseconds. Zero is the missing-date sentinel.
    (value.unsigned_abs() >= 10_000_000_000)
        .then(|| chrono::DateTime::from_timestamp_millis(value))
        .flatten()
        .and_then(|date| decade(date.year()))
}

// Isolated descriptors such as "(Live)", "[Jazz]" and "Piano Version"
// carry meaning that the same word in "Live Forever" or "Piano Man" doesn't.
fn qualifier(text: &str, out: &mut Clues) {
    let raw = text.trim();
    let part = [" version", " ver.", " ver", "版"]
        .iter()
        .find_map(|suffix| raw.strip_suffix(*suffix))
        .unwrap_or(raw);
    if let Some(label) = Tag::parse(part, false).and_then(|tag| tag.en) {
        out.add(label);
    }
    if part.len() == 4
        && let Ok(year) = part.parse()
    {
        out.decade = out.decade.or_else(|| decade(year));
    }
    if part.starts_with("live in ")
        || part.ends_with(" live")
        || part
            .strip_prefix("live ")
            .is_some_and(|suffix| suffix.len() == 4 && suffix.parse::<u16>().is_ok())
    {
        out.add("Live");
    }
    if part.starts_with("cover by ") || part.ends_with(" cover") {
        out.add("Cover");
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Field {
    Title,
    Album,
    Folder,
}

fn inspect(text: &str, field: Field) -> Clues {
    let mut out = Clues::default();
    if text.is_empty() || text.len() > 2048 {
        return out;
    }
    let lower = text.trim().to_lowercase();
    let raw = lower.as_str();
    if field == Field::Folder {
        qualifier(raw, &mut out);
    }
    if field != Field::Title
        && let Some(year) = raw.get(..4)
        && raw.get(4..).is_some_and(|rest| {
            [" - ", ". ", "年", " · "]
                .iter()
                .any(|s| rest.starts_with(*s))
        })
        && let Ok(year) = year.parse()
    {
        out.decade = out.decade.or_else(|| decade(year));
    }
    for (open, close) in [
        ('(', ')'),
        ('[', ']'),
        ('（', '）'),
        ('【', '】'),
        ('「', '」'),
    ] {
        for suffix in raw.split(open).skip(1).take(5) {
            if let Some((part, _)) = suffix.split_once(close) {
                qualifier(part, &mut out);
            }
        }
    }
    for sep in [" - ", " – ", " — ", " · "] {
        if let Some((_, part)) = raw.rsplit_once(sep) {
            qualifier(part, &mut out);
        }
    }
    let plain = raw.replace(|c: char| !c.is_ascii_alphanumeric(), " ");
    let words = format!(
        " {} ",
        plain.split_ascii_whitespace().collect::<Vec<_>>().join(" ")
    );
    let has = |any: &[&str]| any.iter().any(|needle| raw.contains(*needle));
    let token = |any: &[&str]| any.iter().any(|needle| words.contains(*needle));
    if token(&[
        " ost ",
        " o s t ",
        " soundtrack ",
        " original score ",
        " motion picture score ",
    ]) || has(&[
        "原声带",
        "原聲帶",
        "电影原声",
        "影视原声",
        "游戏原声",
        "电视剧原声",
        "サウンドトラック",
        "主题曲",
        "片尾曲",
        "片头曲",
        "主題歌",
    ]) {
        out.add("Soundtrack");
    }
    if has(&["动画原声", "动漫原声", "アニメ主題歌", "tvアニメ"])
        || token(&[" anime soundtrack ", " anime ost "])
    {
        out.add("Anime");
    }
    if has(&[
        "交响曲",
        "交響曲",
        "协奏曲",
        "協奏曲",
        "奏鸣曲",
        "弦乐四重奏",
    ]) || token(&[
        " symphony no ",
        " sonata no ",
        " piano sonata ",
        " violin sonata ",
        " piano concerto ",
        " string quartet ",
        " concerto in ",
    ]) {
        out.add("Classical");
    }
    if has(&[
        "钢琴曲",
        "钢琴版",
        "钢琴独奏",
        "钢琴奏鸣曲",
        "钢琴协奏曲",
        "鋼琴版",
        "ピアノ曲",
        "ピアノソロ",
    ]) || token(&[
        " piano version ",
        " piano ver ",
        " piano solo ",
        " solo piano ",
        " piano concerto ",
        " piano sonata ",
        " piano cover ",
    ]) {
        out.add("Piano");
    }
    if has(&["管弦乐版", "交响乐版", "管弦楽"])
        || token(&[
            " orchestral version ",
            " orchestral mix ",
            " symphony orchestra ",
        ])
    {
        out.add("Orchestral");
    }
    if has(&[
        "演唱会",
        "演唱會",
        "音乐会现场",
        "现场版",
        "現場版",
        "现场录音",
        "现场演绎",
        "ライブ盤",
    ]) || token(&[
        " live at ",
        " live from ",
        " live version ",
        " live recording ",
        " in concert ",
        " live session ",
    ]) {
        out.add("Live");
    }
    if has(&["不插电", "不插電", "原声吉他版"])
        || token(&[
            " unplugged ",
            " acoustic version ",
            " acoustic ver ",
            " acoustic mix ",
        ])
    {
        out.add("Acoustic");
    }
    if has(&["纯音乐", "純音樂", "器乐版", "演奏版"])
        || token(&[
            " instrumental version ",
            " instrumental ver ",
            " instrumental mix ",
        ])
    {
        out.add("Instrumental");
    }
    if has(&["伴奏版", "伴奏带", "カラオケ"]) || token(&[" off vocal ", " karaoke "]) {
        out.add("Karaoke");
    }
    if has(&["翻唱版"]) || token(&[" cover version ", " piano cover "]) {
        out.add("Cover");
    }
    if has(&["混音版", "リミックス"]) || token(&[" remix ", " remixes "]) {
        out.add("Remix");
    }
    if has(&["重制版", "重製版", "リマスター"]) || token(&[" remaster ", " remastered "])
    {
        out.add("Remastered");
    }
    if token(&[" radio edit "]) {
        out.add("Radio edit");
    }
    if token(&[" extended mix "]) {
        out.add("Extended mix");
    }
    if token(&[" a cappella ", " acapella "]) || has(&["无伴奏人声", "清唱版"]) {
        out.add("A cappella");
    }
    for (phrase, label) in [
        (" jazz version ", "Jazz"),
        (" rock version ", "Rock"),
        (" hip hop version ", "Hip-Hop"),
        (" city pop ", "City Pop"),
        (" lo fi beats ", "Lo-Fi"),
        (" lofi beats ", "Lo-Fi"),
        (" jazz standards ", "Jazz"),
        (" classical essentials ", "Classical"),
        (" electronic music ", "Electronic"),
        ("爵士版", "Jazz"),
        ("爵士乐", "Jazz"),
        ("摇滚版", "Rock"),
        ("摇滚乐", "Rock"),
        ("民谣版", "Folk"),
        ("古典音乐", "Classical"),
        ("电子舞曲", "EDM"),
        ("国风版", "Chinese style"),
    ] {
        if words.contains(phrase) || raw.contains(phrase) {
            out.add(label);
        }
    }
    out
}

pub(super) fn metadata_tags(title: &str, album: &str) -> Vec<String> {
    let mut clues = inspect(title, Field::Title);
    clues.merge(&inspect(album, Field::Album), false);
    clues.finish();
    clues.labels.into_iter().map(str::to_owned).collect()
}

#[derive(Default)]
pub(super) struct Metadata<'a> {
    albums: HashMap<&'a str, Clues>,
    folders: HashMap<&'a Path, Clues>,
}

impl<'a> Metadata<'a> {
    pub(super) fn for_track(
        &mut self,
        track: &'a forma_library::Track,
        roots: &[PathBuf],
    ) -> Clues {
        let mut result = inspect(&track.title, Field::Title);
        let album = self
            .albums
            .entry(&track.album)
            .or_insert_with(|| inspect(&track.album, Field::Album));
        result.merge(album, false);
        if track.cue_start.is_none()
            && let Some(name) = track.path.file_stem().and_then(|s| s.to_str())
            && name != track.title
            && (name.contains(['(', '[', '（', '【']) || track.title.is_empty())
        {
            result.merge(&inspect(name, Field::Title), true);
        }
        if let Some(dir) = track.path.parent() {
            let folder = self.folders.entry(dir).or_insert_with(|| {
                let mut folder = Clues::default();
                for parent in dir.ancestors().take(3) {
                    if let Some(name) = parent.file_name().and_then(|s| s.to_str()) {
                        folder.merge(&inspect(name, Field::Folder), true);
                    }
                    if roots.iter().any(|root| root == parent) {
                        break;
                    }
                }
                folder
            });
            result.merge(folder, true);
        }
        result.decade = track
            .published
            .and_then(published)
            .or(album.decade)
            .or(result.decade);
        result.finish();
        result
    }
}

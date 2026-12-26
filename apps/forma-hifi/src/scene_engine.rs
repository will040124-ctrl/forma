//! Player-facing registry. Resolve a profile once on selection or reload.
//! Rendering only borrows an immutable timeline. The library scan, file IO
//! and deserialization always run outside GPUI's render callback.
mod exchange;
pub(crate) mod performance;
mod studio;
use crate::i18n::text as tr;
use crate::{
    lyric_backdrop::StageBackdropMode,
    lyrics_page::LyricStyle,
    state::{AppState, app_profile_dir},
};
use forma_scene::{MAX_BYTES, Quality, Theme};
use gpui::Context;
use std::{
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
};

const LIMIT: usize = 32;
const ATRIUM: &[u8] = include_bytes!("../../../tools/forma-scenes/themes/atrium.json");
const TIDE: &[u8] = include_bytes!("../../../tools/forma-scenes/themes/tide.json");
const WALL: &[u8] = include_bytes!("../../../tools/forma-scenes/themes/wall.json");
const SCHEMA: &str = "forma-scene.schema.json";

pub(crate) fn wall() -> &'static Theme {
    static BASE: OnceLock<Theme> = OnceLock::new();
    BASE.get_or_init(|| Theme::parse(WALL).expect("embedded wall timeline"))
}

#[derive(Default)]
pub(crate) struct Preferences {
    pub quality: Quality,
    pub director: performance::Mode,
    selected: [String; 2],
}

impl Preferences {
    pub fn read(&mut self, key: &str, value: &str) {
        match key {
            "scene.director" => {
                self.director = performance::Mode::ALL
                    .into_iter()
                    .find(|v| v.id() == value)
                    .unwrap_or_default()
            }
            "scene.quality" => self.quality = Quality::parse(value).unwrap_or_default(),
            "scene.wall" | "scene.rain"
                if value.len() <= 1024 && !value.chars().any(char::is_control) =>
            {
                self.selected[usize::from(key == "scene.rain")] = value.to_owned();
            }
            _ => {}
        }
    }

    pub fn write(&self, text: &mut String) {
        use std::fmt::Write;
        let _ = writeln!(text, "scene.quality={}", self.quality.id());
        let _ = writeln!(text, "scene.director={}", self.director.id());
        for (name, id) in ["wall", "rain"].into_iter().zip(&self.selected) {
            if !id.is_empty() {
                let _ = writeln!(text, "scene.{name}={id}");
            }
        }
    }
}

#[derive(Clone)]
pub(crate) struct Entry {
    pub id: String,
    pub theme: Arc<Theme>,
}

impl Entry {
    pub fn display_name(&self) -> &str {
        match self.id.as_str() {
            "atrium" => tr("余烬天井", "Ember Court"),
            "tide" => tr("潮汐观测站", "Tide Station"),
            _ => self.theme.name(),
        }
    }

    pub fn file_name(&self) -> Option<&str> {
        self.id.strip_prefix("file/")
    }
}

// Keep the file name separate from diagnostics so changing the interface
// language also updates warnings from the last background scan.
pub(crate) enum SceneIssue {
    Limit(usize),
    Directory(String),
    File {
        name: String,
        kept: bool,
        reason: String,
    },
}

impl SceneIssue {
    pub fn message(&self) -> String {
        match self {
            Self::Limit(n) => crate::ui_format!(
                "共 {n} 个文件，按文件名读取前 {LIMIT} 个",
                "Found {n} files. Only the first {LIMIT} in name order are loaded."
            ),
            Self::Directory(e) => crate::ui_format!(
                "主题目录读取失败 · {e}",
                "Couldn’t read the themes folder · {e}"
            ),
            Self::File { name, kept, reason } => {
                let status = if *kept {
                    tr("沿用上次版本", "Using the last valid version")
                } else {
                    tr("已跳过", "Skipped")
                };
                let detail = if crate::i18n::wide() {
                    english_issue(reason)
                } else {
                    reason.clone()
                };
                format!("{name} · {status}\n{detail}")
            }
        }
    }
}

// The portable parser reports validation failures in Chinese. Keep native
// file-system messages and the original serde diagnostic intact.
fn english_issue(reason: &str) -> String {
    if let Some((_, detail)) = reason
        .strip_prefix("第 ")
        .and_then(|s| s.split_once(" 列，"))
    {
        return detail.to_owned();
    }
    if let Some(shot) = reason.strip_prefix("镜头 ") {
        if let Some((index, detail)) = shot
            .split_once('，')
            .filter(|(i, _)| i.parse::<usize>().is_ok())
        {
            return format!("Shot {index} · {}", english_issue(detail));
        }
        if let Some((index, detail)) = shot.split_once(' ') {
            let message = match detail {
                "至少持续 0.05 秒，请核对顺序" => {
                    "Check the order. Each shot must last at least 0.05 s."
                }
                "的转场须在新镜头内完成，首个镜头无需转场" => {
                    "Transitions start with shot 2 or later and must fit in the new shot."
                }
                "的关键帧需从 0 秒开始，全部关键帧最多 256 个" => {
                    "Start keyframes at 0 s and use at most 256 in total."
                }
                "的关键帧超出镜头或间隔不足 0.05 秒" => {
                    "Keep keyframes within the shot, at least 0.05 s apart."
                }
                _ => return reason.to_owned(),
            };
            return format!("Shot {index} · {message}");
        }
    }
    if let Some((key, bounds)) = reason.split_once(" 需在 ")
        && let Some((min, max)) = bounds
            .strip_suffix(" 之间")
            .and_then(|s| s.split_once(" 到 "))
    {
        return format!("{key} must be between {min} and {max}.");
    }
    match reason {
        "单个主题最大 256 KiB" => "Theme files must be 256 KiB or smaller.",
        "主题版本不受支持，请使用版本 1 或 2" => "Use theme format version 1 or 2.",
        "镜头须在地面之上，空间镜头的 z 需小于 23.9" => {
            "The camera must be above the floor. In space, keep z below 23.9."
        }
        "主题标识无效。只支持本地格式说明" => {
            "Invalid theme identifier. Use the local schema."
        }
        "主题名称需为 1 到 60 个可见字符" => {
            "Use 1 to 60 visible characters for the theme name."
        }
        "主题时长需在 0.1 到 900 秒之间" => {
            "Theme duration must be between 0.1 and 900 s."
        }
        "空间最多容纳 64 个构件" => "A scene can contain up to 64 blocks.",
        "构件的每一维都需满足 min < max" => "Each block needs min < max on every axis.",
        "需要 1 到 64 个镜头，第一个镜头从 0 秒开始" => {
            "Use 1 to 64 shots and start the first at 0 s."
        }
        "同一主题内不能混用雨窗和实体表面" => {
            "Keep rain in a separate theme from wall and space."
        }
        "旧版建筑组仅可在独立预览器中使用" => {
            "Legacy building groups require the standalone viewer."
        }
        "仅支持标准场景和固定墙面，至少需要两个关键帧" => {
            "Use a standard scene or fixed wall with at least two keyframes."
        }
        _ => reason,
    }
    .to_owned()
}

pub(crate) struct SceneEngine {
    pub prefs: Preferences,
    pub entries: Vec<Entry>,
    pub issues: Vec<SceneIssue>,
    pub loading: bool,
    transfer: Option<exchange::Transfer>,
    active: [Option<Arc<Theme>>; 2],
    cache: performance::Cached,
    studio: Option<Box<studio::Studio>>,
}

impl SceneEngine {
    pub fn new(prefs: Preferences) -> Self {
        let mut registry = Self {
            prefs,
            entries: [("atrium", ATRIUM), ("tide", TIDE)]
                .into_iter()
                .map(|(id, data)| Entry {
                    id: id.to_owned(),
                    theme: Arc::new(Theme::parse(data).expect("embedded scene timeline")),
                })
                .collect(),
            issues: Vec::new(),
            loading: false,
            transfer: None,
            active: [None, None],
            cache: Default::default(),
            studio: None,
        };
        registry.resolve();
        registry
    }

    pub(crate) fn editing(&self) -> bool {
        self.studio.is_some()
    }

    // A file removed outside the player can still be active, or referenced
    // by a saved selection. Never reuse that name for a new copy.
    fn reserved_names(&self) -> Vec<String> {
        self.entries
            .iter()
            .filter_map(Entry::file_name)
            .chain(self.prefs.selected.iter().filter_map(|s| s.strip_prefix("file/")))
            .map(str::to_owned)
            .collect()
    }

    fn resolve(&mut self) {
        self.active = std::array::from_fn(|slot| {
            self.entries
                .iter()
                .find(|entry| {
                    entry.id == self.prefs.selected[slot]
                        && usize::from(entry.theme.surface().glass()) == slot
                })
                .map(|entry| entry.theme.clone())
        });
    }

    pub fn selected(&self, glass: bool, id: &str) -> bool {
        let slot = usize::from(glass);
        if self.active[slot].is_none() {
            id.is_empty()
        } else {
            self.prefs.selected[slot] == id
        }
    }

    pub fn active_name(&self, mode: StageBackdropMode) -> Option<&str> {
        let current = self.active(mode)?;
        self.entries
            .iter()
            .find(|entry| Arc::ptr_eq(&entry.theme, current))
            .map(Entry::display_name)
    }

    pub fn active(&self, mode: StageBackdropMode) -> Option<&Arc<Theme>> {
        match mode {
            StageBackdropMode::Relief => self.active[0].as_ref(),
            StageBackdropMode::NebbiaNight => self.active[1].as_ref(),
            _ => None,
        }
    }
}

fn directory() -> Option<PathBuf> {
    app_profile_dir().map(|dir| dir.join("themes"))
}

fn read_theme_bytes(path: &Path) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    fs::File::open(path)
        .and_then(|file| file.take(MAX_BYTES as u64 + 1).read_to_end(&mut bytes))
        .map_err(|e| e.to_string())?;
    Ok(bytes)
}

#[derive(Default)]
struct Scan {
    entries: Vec<Entry>,
    issues: Vec<SceneIssue>,
}

fn scan(dir: &Path, previous: &[Entry]) -> io::Result<Scan> {
    let mut result = Scan::default();
    let mut files = Vec::new();
    let listing = match fs::read_dir(dir) {
        Ok(it) => it,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(result),
        Err(e) => return Err(e),
    };
    for item in listing {
        let item = item?;
        let path = item.path();
        if !path
            .extension()
            .is_some_and(|x| x.eq_ignore_ascii_case("json"))
        {
            continue;
        }
        let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if name.eq_ignore_ascii_case(SCHEMA)
            || name.chars().any(char::is_control)
            || !item.file_type()?.is_file()
        {
            continue;
        }
        files.push((name.to_owned(), path));
    }
    files.sort_unstable();
    if files.len() > LIMIT {
        result.issues.push(SceneIssue::Limit(files.len()));
    }
    for (name, path) in files.into_iter().take(LIMIT) {
        let id = format!("file/{name}");
        match read_theme_bytes(&path).and_then(|bytes| Theme::parse(&bytes)) {
            Ok(theme) => result.entries.push(Entry {
                id,
                theme: Arc::new(theme),
            }),
            Err(error) => {
                let previous = previous.iter().find(|entry| entry.id == id);
                if let Some(good) = previous {
                    result.entries.push(good.clone());
                }
                result.issues.push(SceneIssue::File {
                    name,
                    kept: previous.is_some(),
                    reason: error.chars().take(150).collect(),
                });
            }
        }
    }
    Ok(result)
}

impl AppState {
    pub(crate) fn reload_scenes(&mut self, announce: bool, cx: &mut Context<Self>) {
        let Some(dir) = directory() else { return };
        if self.scenes.busy() {
            return;
        }
        self.scenes.transfer = None;
        self.scenes.loading = true;
        let previous = self.scenes.entries.clone();
        let task = cx
            .background_executor()
            .spawn(async move { scan(&dir, &previous) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |state, cx| {
                let catalog = &mut state.scenes;
                catalog.loading = false;
                let message = match result {
                    Ok(scan) => {
                        let count = scan.entries.len();
                        catalog.entries.retain(|entry| entry.file_name().is_none());
                        catalog.entries.extend(scan.entries);
                        catalog.issues = scan.issues;
                        catalog.resolve();
                        if catalog.issues.is_empty() {
                            crate::ui_format!(
                                "已更新主题目录，找到 {count} 个本地主题",
                                "Local themes loaded · {count}"
                            )
                        } else {
                            crate::ui_format!(
                                "有 {} 条提示，请查看主题引擎",
                                "See Theme engine for details · Issues found {}",
                                catalog.issues.len()
                            )
                        }
                    }
                    Err(e) => {
                        catalog.issues = vec![SceneIssue::Directory(e.to_string())];
                        tr(
                            "主题目录读取失败，已保留原设置",
                            "Couldn’t read the themes folder. Existing settings kept.",
                        )
                        .into()
                    }
                };
                if announce {
                    state.show_toast(message, state.palette().accent, cx);
                }
                cx.notify();
            });
        })
        .detach();
        if announce {
            cx.notify();
        }
    }

    pub(crate) fn open_scenes(&mut self, cx: &mut Context<Self>) {
        let Some(dir) = directory() else { return };
        match fs::create_dir_all(&dir) {
            Ok(()) => cx.open_with_system(&dir),
            Err(e) => self.show_toast(
                crate::ui_format!(
                    "无法打开主题目录 · {e}",
                    "Couldn’t open the themes folder · {e}"
                ),
                self.palette().accent,
                cx,
            ),
        }
    }

    pub(crate) fn choose_theme(&mut self, glass: bool, id: &str, cx: &mut Context<Self>) {
        if !id.is_empty()
            && !self
                .scenes
                .entries
                .iter()
                .any(|entry| entry.id == id && entry.theme.surface().glass() == glass)
        {
            return;
        }
        let style = if glass {
            LyricStyle::Nebbia
        } else {
            LyricStyle::Doom
        };
        let mode = style.paired_backdrop();
        if (self.lyric_style != style || self.stage_backdrop_mode != mode)
            && !self.choose_visual_scene(style, mode, cx)
        {
            return;
        }
        self.scenes.prefs.selected[usize::from(glass)] = id.to_owned();
        self.scenes.resolve();
        if !self.scenes.transferring() {
            self.scenes.transfer = None;
        }
        self.set_lyrics_view(true, cx);
        self.save_settings();
        cx.notify();
    }
}

//! Unified Ctrl+K Global Command Palette: blends high-value quick actions
//! (Glass-Etched Acoustics, curated scenes, WASAPI output, theme, audio settings)
//! directly into the existing search modal.

use forma_ui::ControlFeedback as _;
use crate::i18n::{Language, text as phrase};
use forma_ui::{Icon, IconKind, ReliefKind, ReliefMotion};
use gpui::{prelude::*, px, rgb, AnyElement, Context, ElementId};

use crate::lyrics_page::LyricStyle;
use crate::state::AppState;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CommandId {
    AllSongs,
    MyPlaylists,
    OfflineMusic,
    TogglePlayerLyrics,
    ToggleAcousticConsole,
    ToggleImmersiveStage,
    SelectScene(LyricStyle),
    ToggleExclusiveOutput,
    ToggleTheme,
    UserGuide,
    SetLanguage(Language),
    MusicSources,
    Downloads,
    OpenAudioSettings,
    History,
    Studio(crate::state::studio::Section),
    Atlas,
    Clips,
    Workshop,
    ThemeStudio,
    Versions,
    AlbumInfo,
    Maintenance,
    ListeningTools,
    #[cfg(windows)]
    Mini,
    #[cfg(windows)]
    DesktopPreferences,
}

impl CommandId {
    fn icon(self) -> IconKind {
        use crate::state::studio::Section;
        use CommandId::*;
        match self {
            AllSongs => IconKind::Queue,
            MyPlaylists | Studio(Section::Lists) => IconKind::Playlist,
            OfflineMusic => IconKind::Folder,
            TogglePlayerLyrics | Workshop => IconKind::Lyrics,
            ToggleAcousticConsole | OpenAudioSettings => IconKind::Sliders,
            ToggleImmersiveStage => IconKind::Expand,
            SelectScene(_) | ThemeStudio => IconKind::Scene,
            ToggleExclusiveOutput => IconKind::VolumeHigh,
            ToggleTheme => IconKind::Appearance,
            UserGuide => IconKind::External,
            SetLanguage(_) => IconKind::Language,
            MusicSources | AlbumInfo => IconKind::Disc,
            Downloads => IconKind::Download,
            History => IconKind::Refresh,
            Studio(Section::Saved) => IconKind::Heart,
            Studio(Section::Today | Section::Related) => IconKind::Compass,
            Studio(Section::Report) | Clips => IconKind::WaveScan,
            Atlas => IconKind::MusicMap,
            Versions => IconKind::CopyCheck,
            Maintenance => IconKind::Settings,
            ListeningTools => IconKind::Repeat,
            #[cfg(windows)]
            Mini => IconKind::MiniPlayer,
            #[cfg(windows)]
            DesktopPreferences => IconKind::Layers,
        }
    }
}

#[derive(Clone, Debug)]
pub struct PaletteCommand {
    pub id: CommandId,
    pub title: &'static str,
    pub subtitle: &'static str,
    pub shortcut: &'static str,
    pub keywords: &'static str,
}

pub fn all_commands(state: &AppState) -> Vec<PaletteCommand> {
    localized_commands(state, crate::i18n::current())
}

fn localized_commands(state: &AppState, language: Language) -> Vec<PaletteCommand> {
    let command_label = |zh, en| crate::i18n::text_for(language, zh, en);
    let exclusive = matches!(state.audio_output.mode, forma_audio::OutputMode::Exclusive);
    let mut commands = vec![
        PaletteCommand {
            id: CommandId::AllSongs,
            title: command_label("音乐库 · 全部歌曲", "Library · All songs"),
            subtitle: command_label("按歌名、艺术家或专辑搜索本地文件和在线收藏", "Search local tracks and online favorites by title, artist or album"),
            shortcut: "",
            keywords: "library songs yinyueku gequ",
        },
        PaletteCommand {
            id: CommandId::MyPlaylists,
            title: command_label("我的歌单", "My playlists"),
            subtitle: command_label("管理本机歌单、智能规则与 M3U 文件", "Manage local playlists, smart rules and M3U files"),
            shortcut: "",
            keywords: "playlist gedan m3u8",
        },
        PaletteCommand {
            id: CommandId::OfflineMusic,
            title: command_label("离线音乐", "Offline music"),
            subtitle: command_label("浏览已下载到曲库的歌曲", "Browse songs downloaded to your library"),
            shortcut: "",
            keywords: "lixian yinyue",
        },
        PaletteCommand {
            id: CommandId::TogglePlayerLyrics,
            title: if state.player_showing_lyrics() { command_label("切回专辑封面", "Show album cover") } else { command_label("打开歌词页", "Show lyrics") },
            subtitle: command_label("在当前歌曲的封面和同步歌词之间切换", "Switch between the album cover and synced lyrics"),
            shortcut: "L",
            keywords: "lyrics cover 歌词 封面",
        },
        PaletteCommand {
            id: CommandId::Atlas,
            title: command_label("打开音乐地图", "Open Music Map"),
            subtitle: command_label("探索声音相近的本地歌曲，创建私人电台", "Find similar songs in your library and start a personal radio station"),
            shortcut: "",
            keywords: "atlas map radio yinyueditu ditu 星图 近邻 相似 私人电台",
        },
        PaletteCommand {
            id: CommandId::Clips,
            title: command_label("片段收藏", "Saved clips"),
            subtitle: command_label("标记歌词或波形，回听喜欢的片段和演出", "Mark a lyric or waveform and replay your favorite moments"),
            shortcut: "",
            keywords: "clips clip 片段 收藏这段 选段 书签 pianduan",
        },
        PaletteCommand {
            id: CommandId::Workshop,
            title: command_label("歌词工作室", "Lyrics studio"),
            subtitle: command_label("比较歌词来源，校准时间，编辑与导出演出", "Compare sources, adjust timing, edit and export lyrics"),
            shortcut: "",
            keywords: "lrc ttml lyrics studio 工作室 编辑 时间轴 调整 geci",
        },
        PaletteCommand {
            id: CommandId::ThemeStudio,
            title: command_label("主题工作台", "Theme Studio"),
            subtitle: command_label("编辑雨窗、墙面或空间的光照、镜头与转场", "Edit lighting, cameras and transitions for rain, walls or spaces"),
            shortcut: "",
            keywords: "主题工作台 主题编辑 镜头 关键帧 雨窗 墙面 theme studio scene editor keyframes テーマスタジオ Designstudio",
        },
        PaletteCommand {
            id: CommandId::Versions,
            title: command_label("多版本试听", "Compare versions"),
            subtitle: command_label("对齐同一段音乐，切换 A / B 版本并指定默认录音", "A/B the same passage and set a preferred recording"),
            shortcut: "",
            keywords: "versions 对比 版本比较 试听 banben 发行版 查重",
        },
        PaletteCommand {
            id: CommandId::AlbumInfo,
            title: command_label("专辑资料", "Album info"),
            subtitle: command_label("补充封面、发行年份、流派与唱片公司", "Add artwork, release year, genre and label"),
            shortcut: "",
            keywords: "album metadata tags 专辑信息 补全 zhuanji",
        },
        PaletteCommand {
            id: CommandId::Maintenance,
            title: command_label("曲库修复", "Repair library"),
            subtitle: command_label("增量扫描曲库，重新关联移动或更名的文件", "Scan for changes and reconnect moved or renamed files"),
            shortcut: "",
            keywords: "rescan relink repair 缺失文件 修复 重新关联 xiufu",
        },
        PaletteCommand {
            id: CommandId::ToggleAcousticConsole,
            title: if state.hub_acoustic_mode {
                command_label("主播放卡：切回纯净专辑封面", "Player · Show album cover")
            } else {
                command_label("主播放卡：打开玻璃蚀刻声学仪", "Player · Show audio meters")
            },
            subtitle: command_label("在播放卡玻璃面上直接显示实时频谱、电平刻度与相位仪", "Show live spectrum, levels and phase on the player glass"),
            shortcut: "",
            keywords: "acoustic meter spectrum 声学 仪表 频谱 电平 相位",
        },
        PaletteCommand {
            id: CommandId::ToggleImmersiveStage,
            title: if state.immersive.stage_visible() {
                command_label("返回空间画布", "Back to workspace")
            } else {
                command_label("进入全屏沉浸舞台", "Enter full screen")
            },
            subtitle: command_label("切换全屏动态场景与歌词舞台", "Switch between the workspace and the full-screen lyrics stage"),
            shortcut: "F",
            keywords: "stage immersive 沉浸 舞台 全屏 主画布",
        },
        #[cfg(windows)]
        PaletteCommand {
            id: CommandId::SelectScene(LyricStyle::Doom),
            title: command_label("场景 · DOOM 留痕", "Scene · DOOM"),
            subtitle: command_label("让歌词刻进站墙，光从字槽里掠过", "Light traces the lyrics carved into a concrete wall"),
            shortcut: "",
            keywords: "doom relief 留痕 末日 余晖 刻字 混凝土 歌词",
        },
        PaletteCommand {
            id: CommandId::SelectScene(LyricStyle::Nebbia),
            title: command_label("场景 · 雾笺手写", "Scene · Misty glass"),
            subtitle: command_label("在窗雾上逐笔写出歌词", "Lyrics appear stroke by stroke on a fogged window"),
            shortcut: "",
            keywords: "nebbia scene 雾笺 雨窗 手写 场景 歌词",
        },
        PaletteCommand {
            id: CommandId::SelectScene(LyricStyle::Roma),
            title: command_label("场景 · 罗马", "Scene · Rome"),
            subtitle: command_label("沿红绸走过拱廊，从石阶上的光斑仰望穹顶", "Follow a crimson ribbon from sunlit steps to a vaulted dome"),
            shortcut: "",
            keywords: "roma rome 罗马 石刻 拱廊 碑铭 场景 歌词",
        },
        PaletteCommand {
            id: CommandId::SelectScene(LyricStyle::Monet),
            title: command_label("场景 · 莫奈", "Scene · Monet"),
            subtitle: command_label("穿过夏日花田，从一朵虞美人走到红伞下", "Walk past summer poppies to a red parasol"),
            shortcut: "",
            keywords: "monet 莫奈 花园 花田 红伞 印象派 光影 场景 歌词",
        },
        PaletteCommand {
            id: CommandId::SelectScene(LyricStyle::Album),
            title: command_label("场景 · 专辑取色", "Scene · Album colors"),
            subtitle: command_label("封面的颜色落在唱片上，纸张撕开的缺口化成飞燕", "Cover colors wash over vinyl as torn paper turns into swallows"),
            shortcut: "",
            keywords: "album color 专辑 取色 封面 色谱 场景 歌词",
        },
        PaletteCommand {
            id: CommandId::SelectScene(LyricStyle::Mad),
            title: command_label("场景 · MAD", "Scene · MAD"),
            subtitle: command_label("破格 · 从专辑封面取色，逐字切分、放大与重组", "Words split, zoom and regroup in colors from the album cover"),
            shortcut: "",
            keywords: "MAD mad 破格 动态排版 专辑取色 音乐 文字 场景 歌词",
        },
        PaletteCommand {
            id: CommandId::SelectScene(LyricStyle::Coast),
            title: command_label("场景 · 海风电车", "Scene · Coastal tram"),
            subtitle: command_label("从晴空下的海边道口，乘电车驶入晚霞", "Ride from a seaside crossing into the sunset"),
            shortcut: "",
            keywords: "coast sea wind train 海风电车 海边 道口 动画 场景 歌词",
        },
        #[cfg(all(windows, feature = "cinema-preview"))]
        PaletteCommand {
            id: CommandId::SelectScene(LyricStyle::Orbit),
            title: command_label("场景 · 星轨纸页", "Scene · Orbit"),
            subtitle: command_label("跟随歌声在字间移动，重音处点亮星轨", "Follow the vocals as each accent lights a trail of stars"),
            shortcut: "",
            keywords: "orbit 星轨纸页 星轨 纸页 逐字 排版 镜头 动画 场景 歌词",
        },
        #[cfg(all(windows, feature = "cinema-preview"))]
        PaletteCommand {
            id: CommandId::SelectScene(LyricStyle::Journal),
            title: command_label("场景 · 构筑手稿", "Scene · Architectural sketch"),
            subtitle: command_label("建筑线稿随歌声展开，歌词沿透视线落笔", "Lyrics follow the lines of a drawing that unfolds with the vocals"),
            shortcut: "",
            keywords: "构筑手稿 建筑 线稿 结构线 透视 素描 封面取色 sketch architecture journal travel scrapbook 旅行手账 旅行手帐 日记 拼贴 手写 逐字 排版 场景 歌词",
        },
        PaletteCommand {
            id: CommandId::SelectScene(LyricStyle::Scroll),
            title: command_label("场景 · 经典滚动", "Scene · Classic scroll"),
            subtitle: command_label("逐行跟唱，滚动浏览整首歌词", "Follow the current line or scroll through the full lyrics"),
            shortcut: "",
            keywords: "scroll 经典 滚动 场景 歌词",
        },
        PaletteCommand {
            id: CommandId::ToggleExclusiveOutput,
            title: if exclusive {
                command_label("切换为 WASAPI 共享模式", "Switch to WASAPI shared")
            } else {
                command_label("切换为 WASAPI 独占模式", "Switch to WASAPI exclusive")
            },
            subtitle: command_label("切换输出模式，实际采样率和处理步骤可在信号链中查看", "Change output mode and inspect the sample rate and processing in the signal path"),
            shortcut: "",
            keywords: "wasapi exclusive shared 独占 共享 音频 输出",
        },
        PaletteCommand {
            id: CommandId::ToggleTheme,
            title: if state.theme_light {
                command_label("切换深色玻璃主题", "Switch to dark glass")
            } else {
                command_label("切换浅色玻璃主题", "Switch to light glass")
            },
            subtitle: command_label("切换全局光学液态玻璃浅色 / 深色外观", "Change the glass appearance across Forma"),
            shortcut: "",
            keywords: "theme dark light 深色 浅色 主题 外观",
        },
        PaletteCommand {
            id: CommandId::ListeningTools,
            title: command_label("睡眠定时与 A–B 循环", "Sleep timer and A–B loop"),
            subtitle: command_label("按分钟、歌曲或专辑停止，重复练习本地片段", "Stop after a time, song or album, or loop part of a local track"),
            shortcut: "G",
            keywords: "定时 睡眠 停止 定时关闭 ab a-b 循环 复读 sleep timer loop",
        },
        PaletteCommand {
            id: CommandId::Studio(crate::state::studio::Section::Today),
            title: command_label("今日推荐与混合漫游", "Daily picks and mixed radio"),
            subtitle: command_label("从本地与多个在线平台挑选，开启连续漫游", "Start a continuous mix from your library and online sources"),
            shortcut: "",
            keywords: "daily mix radio 每日 混合漫游",
        },
        PaletteCommand {
            id: CommandId::Studio(crate::state::studio::Section::Saved),
            title: command_label("本机收藏", "Saved music"),
            subtitle: command_label("在同一条队列播放本地和在线收藏", "Play local and online favorites in one queue"),
            shortcut: "",
            keywords: "heart saved 我喜欢 收藏",
        },
        PaletteCommand {
            id: CommandId::Studio(crate::state::studio::Section::Related),
            title: command_label("相似歌曲", "Similar songs"),
            subtitle: command_label("从当前歌曲寻找相关曲目与同歌手作品", "Find related tracks and more by the current artist"),
            shortcut: "",
            keywords: "similar 推荐 相似 歌手",
        },
        PaletteCommand {
            id: CommandId::Studio(crate::state::studio::Section::Report),
            title: command_label("听歌报告", "Listening report"),
            subtitle: command_label("查看常听歌手、曲风、音源和时段", "See top artists, genres, sources and listening times"),
            shortcut: "",
            keywords: "report 统计 歌手 时长 周报 年报",
        },
        PaletteCommand {
            id: CommandId::History,
            title: command_label("最近播放", "Recently played"),
            subtitle: command_label("浏览本机的播放历史，点击歌曲重新播放", "Browse your listening history and play a song again"),
            shortcut: "",
            keywords: "history recent 听歌记录 最近播放 播放历史 队列",
        },
        #[cfg(windows)]
        PaletteCommand {
            id: CommandId::Mini,
            title: command_label("切换迷你播放器", "Toggle mini player"),
            subtitle: command_label("打开或关闭置顶的播放小窗", "Show or hide the always-on-top player"),
            shortcut: "",
            keywords: "mini player 小窗 迷你 浮窗 置顶",
        },
        #[cfg(windows)]
        PaletteCommand {
            id: CommandId::DesktopPreferences,
            title: command_label("桌面与快捷键", "Desktop and shortcuts"),
            subtitle: command_label("设置关闭到托盘和全局快捷键", "Set up close to tray and global shortcuts"),
            shortcut: "",
            keywords: "tray hotkey desktop 托盘 后台 热键 全局快捷键",
        },
        PaletteCommand {
            id: CommandId::Downloads,
            title: command_label("下载中心", "Downloads"),
            subtitle: command_label("查看下载进度、重试任务与播放离线音乐", "Check progress, retry downloads and play offline music"),
            shortcut: "",
            keywords: "下载 离线音乐 本地优先 暂停 offline downloads queue",
        },
        PaletteCommand {
            id: CommandId::MusicSources,
            title: command_label("管理音乐源", "Manage music sources"),
            subtitle: command_label("添加平台、扫码登录、切换账号与导入本地播放插件", "Add services, sign in by QR code, switch accounts and import plugins"),
            shortcut: "",
            keywords: "音乐源 音源 插件 扫码 登录 账号 网易云 酷狗 qq 音乐 汽水 波点 LX js source login plugin",
        },
        PaletteCommand {
            id: CommandId::UserGuide,
            title: command_label("使用说明", "User guide"),
            subtitle: concat!("Forma HiFi  ", env!("CARGO_PKG_VERSION")),
            shortcut: "",
            keywords: "help manual guide 帮助 使用说明 版本 关于 Anleitung Hilfe ガイド ヘルプ",
        },
        PaletteCommand {
            id: CommandId::OpenAudioSettings,
            title: command_label("打开音频设置与 10 段 EQ", "Audio settings and 10-band EQ"),
            subtitle: command_label("管理输出设备、采样率、重采样与均衡器", "Manage output devices, sample rate, resampling and EQ"),
            shortcut: "",
            keywords: "settings audio device eq 设置 音频 设备",
        },
    ];
    commands.extend(Language::ALL.map(|target| PaletteCommand {
        id: CommandId::SetLanguage(target),
        title: target.native_name(),
        subtitle: command_label("切换播放器界面语言，保留原文歌词", "Change the interface language and keep the original lyrics"),
        shortcut: "",
        keywords: match target {
            Language::Chinese => "language locale Sprache 言語 语言 中文 简体 Chinese Chinesisch 中国語",
            Language::English => "language locale Sprache 言語 语言 英语 英文 English Englisch 英語",
            Language::Japanese => "language locale Sprache 言語 语言 日语 日文 Japanese Japanisch 日本語",
            Language::German => "language locale Sprache 言語 语言 德语 德文 German Deutsch ドイツ語",
        },
    }));
    commands
}

pub fn matching_commands(raw_query: &str, state: &AppState) -> Vec<PaletteCommand> {
    let trimmed = raw_query.trim();
    let cmds = all_commands(state);
    if trimmed.is_empty() {
        return cmds.into_iter().take(5).collect();
    }
    let command_mode = trimmed.starts_with('>') || trimmed.starts_with('＞');
    let needle = trimmed
        .trim_start_matches(['>', '＞'])
        .trim()
        .to_lowercase();
    if command_mode && needle.is_empty() {
        return cmds;
    }
    // Even in regular search, show every language in its own script.
    if matches!(needle.as_str(), "语言" | "語言" | "言語" | "language" | "languages" | "locale" | "sprache" | "sprachen") {
        return cmds.into_iter()
            .filter(|cmd| matches!(cmd.id, CommandId::SetLanguage(_)))
            .collect();
    }
    let limit = if command_mode { 10 } else { 3 };
    // Keep shortcuts and existing keyword precedence. When a user searches
    // in the other language, show the matching command in the UI language.
    let language = crate::i18n::current();
    let alternate = (language != Language::Chinese && !needle.is_ascii())
        .then(|| localized_commands(state, Language::Chinese));
    let matches = |cmd: &PaletteCommand| {
        cmd.title.to_lowercase().contains(&needle)
            || cmd.subtitle.to_lowercase().contains(&needle)
            || cmd.keywords.to_lowercase().contains(&needle)
    };
    let mut results = cmds.iter().enumerate()
        .filter(|(i, cmd)| matches(cmd) || alternate.as_ref().is_some_and(|v| matches(&v[*i])))
        .take(limit)
        .map(|(_, cmd)| cmd.clone())
        .collect::<Vec<_>>();
    if results.is_empty() && language != Language::English && needle.is_ascii() {
        results.extend(localized_commands(state, Language::English).iter().zip(cmds)
            .filter(|(label, _)| matches(label)).take(limit).map(|(_, cmd)| cmd));
    }
    results
}

impl AppState {
    pub fn execute_palette_command(
        &mut self,
        id: CommandId,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        self.close_search(cx);
        match id {
            CommandId::AllSongs => self.navigate_library(super::library_nav::Destination::Songs, window, cx),
            CommandId::MyPlaylists => self.navigate_library(super::library_nav::Destination::Playlists, window, cx),
            CommandId::OfflineMusic => self.navigate_library(super::library_nav::Destination::Offline, window, cx),
            CommandId::TogglePlayerLyrics => self.toggle_player_lyrics(cx),
            CommandId::ToggleAcousticConsole => {
                self.hub_acoustic_mode = !self.hub_acoustic_mode;
                if self.hub_acoustic_mode && self.hub_page_open {
                    self.unfocus(cx);
                }
                cx.notify();
            }
            CommandId::ToggleImmersiveStage => {
                let next = !self.immersive.stage_visible();
                self.set_immersive(next, window, cx);
            }
            CommandId::SelectScene(style) => {
                self.choose_lyric_scene(style, window, cx);
            }
            CommandId::ToggleExclusiveOutput => {
                let next = match self.audio_output.mode {
                    forma_audio::OutputMode::Exclusive => forma_audio::OutputMode::Shared,
                    forma_audio::OutputMode::Shared => forma_audio::OutputMode::Exclusive,
                };
                self.audio_output.mode = next;
                self.audio_output.strict_exclusive = false;
                self.apply_audio_output(cx);
            }
            CommandId::SetLanguage(lang) => self.set_ui_language(lang, cx),
            CommandId::UserGuide => self.open_player_document(true, cx),
            CommandId::ToggleTheme => {
                self.theme_light = !self.theme_light;
                let p = self.palette();
                self.search_input.update(cx, |i, cx| i.set_palette(p, cx));
                self.save_settings();
                cx.notify();
            }
            CommandId::Versions => self.open_versions(cx),
            CommandId::AlbumInfo => self.open_album_info(cx),
            CommandId::Maintenance => self.open_maintenance(cx),
            CommandId::Clips => self.open_editor(false, window, cx),
            CommandId::Workshop => self.open_editor(true, window, cx),
            CommandId::ThemeStudio => self.open_theme_studio(
                self.lyric_style == LyricStyle::Nebbia, window, cx,
            ),
            CommandId::ListeningTools => self.open_listening_tools(window, cx),
            CommandId::Atlas => {
                if self.immersive.stage_visible() { self.set_immersive(false, window, cx); }
                self.open_atlas(cx);
            }
            CommandId::Studio(section) => {
                if self.immersive.stage_visible() { self.set_immersive(false,window,cx); }
                self.show_studio(section,cx);
            }
            CommandId::History => {
                if self.immersive.stage_visible() { self.set_immersive(false,window,cx); }
                self.show_history(true, cx);
                self.open_canvas_page(0, cx);
            }
            #[cfg(windows)]
            CommandId::Mini | CommandId::DesktopPreferences => {
                if id == CommandId::Mini && crate::desktop::mini_available(cx) {
                    crate::desktop::toggle_mini(window, cx);
                } else if id == CommandId::DesktopPreferences && crate::desktop::settings_available(cx) {
                    crate::desktop::open_settings(cx);
                } else {
                    self.show_toast(phrase("请在日常播放器中使用桌面功能", "Desktop controls are available in the main player"), self.palette().text_muted, cx);
                }
            }
            CommandId::Downloads => self.open_download_center(window, cx),
            CommandId::MusicSources => {
                self.open_sound_preferences(window, cx);
                self.pick_preference(5, cx);
            }
            CommandId::OpenAudioSettings => {
                self.open_sound_preferences(window, cx);
            }
        }
    }

    pub fn render_command_palette_section(
        &self,
        raw_query: &str,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let commands = matching_commands(raw_query, self);
        if commands.is_empty() {
            return None;
        }
        let palette = self.palette();
        let mut col = gpui::div().flex().flex_col().gap(px(2.0)).pb(px(6.0));
        col = col.child(
            gpui::div()
                .px(px(8.0))
                .py(px(6.0))
                .text_size(px(11.0))
                .text_color(rgb(palette.text_muted))
                .child(if raw_query.trim().is_empty() {
                    phrase("快捷指令（输入 > 查看全部）", "Commands · Type > to see all")
                } else {
                    phrase("快捷指令", "Commands")
                }),
        );
        for cmd in commands {
            let cmd_id = cmd.id;
            let motion = ReliefMotion::default();
            let row = gpui::div()
                .id(ElementId::Name(format!("hub:cmd:{cmd_id:?}").into()))
                .relative()
                .role(gpui::Role::Button)
                .aria_label(cmd.title)
                .aria_description(cmd.subtitle)
                .when(!cmd.shortcut.is_empty(), |d| d.aria_keyshortcuts(cmd.shortcut))
                .tab_index(0)
                .w_full()
                .h(px(40.0))
                .px(px(9.0))
                .flex()
                .items_center()
                .rounded(px(forma_ui::RadiusScale::CONTROL))
                .cursor_pointer()
                .focus_visible(move |s| s.bg(rgb(palette.focus_ring).opacity(0.15)))
                .relief_feedback(palette, false, self.reduced, ReliefKind::Inscription, motion.clone())
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.execute_palette_command(cmd_id, window, cx);
                }));
            let content = gpui::div()
                .w_full()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(10.0))
                .child(
                    Icon::builtin(cmd_id.icon(), 15., palette.accent)
                        .relief(motion.clone(), palette)
                        .into_element(),
                )
                .child(
                    gpui::div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(1.0))
                        .child(
                            gpui::div()
                                .truncate()
                                .text_size(px(12.5))
                                .text_color(rgb(palette.text))
                                .child(cmd.title),
                        )
                        .child(
                            gpui::div()
                                .truncate()
                                .text_size(px(10.5))
                                .text_color(rgb(palette.text_muted))
                                .child(cmd.subtitle),
                        ),
                )
                .when(!cmd.shortcut.is_empty(), |row| {
                    row.child(
                        gpui::div()
                            .flex_none()
                            .px(px(6.0))
                            .py(px(2.0))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_size(px(10.5))
                            .text_color(rgb(palette.text_muted))
                            .child(cmd.shortcut),
                    )
                });
            col = col.child(row.child(motion.wrap(content)));
        }
        Some(col.into_any_element())
    }
}

#[gpui::test]
fn download_center_is_searchable_in_both_languages(cx: &mut gpui::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let state = cx.new(|cx| AppState::new(cx, dir.path().to_owned()));
    state.update(cx, |s, _| {
        for (query, title) in [(">离线音乐","离线音乐"),(">全部歌曲","音乐库 · 全部歌曲"),(">我的歌单","我的歌单")] {
            assert_eq!(matching_commands(query, s).first().map(|c| c.title),Some(title));
        }
        for query in [">下载中心", ">offline"] {
            assert_eq!(matching_commands(query, s).first().map(|c| c.title), Some("下载中心"));
        }
        for query in ["语言", ">language", "言語", "Sprache"] {
            let ids = matching_commands(query, s).into_iter().map(|c| c.id).collect::<Vec<_>>();
            assert_eq!(ids, Language::ALL.map(CommandId::SetLanguage));
        }
        for query in ["主题工作台", ">Theme Studio", "テーマスタジオ", "Designstudio"] {
            assert_eq!(matching_commands(query, s).first().map(|c| c.id), Some(CommandId::ThemeStudio));
        }
    });
}

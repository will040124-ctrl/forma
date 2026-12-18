//! Unified Ctrl+K Global Command Palette: blends high-value quick actions
//! (Glass-Etched Acoustics, curated scenes, WASAPI output, theme, audio settings)
//! directly into the existing search modal.

use forma_ui::{Icon, IconKind};
use gpui::{prelude::*, px, rgb, AnyElement, Context, ElementId};

use crate::lyrics_page::LyricStyle;
use crate::state::AppState;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CommandId {
    TogglePlayerLyrics,
    ToggleAcousticConsole,
    ToggleImmersiveStage,
    SelectScene(LyricStyle),
    ToggleExclusiveOutput,
    ToggleTheme,
    MusicSources,
    OpenAudioSettings,
    History,
    Studio(crate::state::studio::Section),
    Atlas,
    Clips,
    Workshop,
    Versions,
    AlbumInfo,
    Maintenance,
    ListeningTools,
    #[cfg(windows)]
    Mini,
    #[cfg(windows)]
    DesktopPreferences,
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
    let exclusive = matches!(state.audio_output.mode, forma_audio::OutputMode::Exclusive);
    vec![
        PaletteCommand {
            id: CommandId::TogglePlayerLyrics,
            title: if state.player_showing_lyrics() { "切回专辑封面" } else { "打开歌词页" },
            subtitle: "在当前歌曲的封面和同步歌词之间切换",
            shortcut: "L",
            keywords: "lyrics cover 歌词 封面",
        },
        PaletteCommand {
            id: CommandId::Atlas,
            title: "打开音乐地图",
            subtitle: "探索声音相近的本地歌曲，创建私人电台",
            shortcut: "",
            keywords: "atlas map radio yinyueditu ditu 星图 近邻 相似 私人电台",
        },
        PaletteCommand {
            id: CommandId::Clips,
            title: "片段收藏",
            subtitle: "标记歌词或波形，回听喜欢的片段和演出",
            shortcut: "",
            keywords: "clips clip 片段 收藏这段 选段 书签 pianduan",
        },
        PaletteCommand {
            id: CommandId::Workshop,
            title: "歌词工作室",
            subtitle: "比较歌词来源，校准时间，编辑与导出演出",
            shortcut: "",
            keywords: "lrc ttml lyrics studio 工作室 编辑 时间轴 调整 geci",
        },
        PaletteCommand {
            id: CommandId::Versions,
            title: "多版本试听",
            subtitle: "对齐同一段音乐，切换 A / B 版本并指定默认录音",
            shortcut: "",
            keywords: "versions 对比 版本比较 试听 banben 发行版 查重",
        },
        PaletteCommand {
            id: CommandId::AlbumInfo,
            title: "专辑资料",
            subtitle: "补充封面、发行年份、流派与唱片公司",
            shortcut: "",
            keywords: "album metadata tags 专辑信息 补全 zhuanji",
        },
        PaletteCommand {
            id: CommandId::Maintenance,
            title: "曲库修复",
            subtitle: "增量扫描曲库，重新关联移动或更名的文件",
            shortcut: "",
            keywords: "rescan relink repair 缺失文件 修复 重新关联 xiufu",
        },
        PaletteCommand {
            id: CommandId::ToggleAcousticConsole,
            title: if state.hub_acoustic_mode {
                "主播放卡：切回纯净专辑封面"
            } else {
                "主播放卡：打开玻璃蚀刻声学仪"
            },
            subtitle: "在播放卡玻璃面上直接显示实时频谱、电平刻度与相位仪",
            shortcut: "",
            keywords: "acoustic meter spectrum 声学 仪表 频谱 电平 相位",
        },
        PaletteCommand {
            id: CommandId::ToggleImmersiveStage,
            title: if state.immersive.stage_visible() {
                "返回空间画布"
            } else {
                "进入全屏沉浸舞台"
            },
            subtitle: "切换全屏动态场景与歌词舞台",
            shortcut: "F",
            keywords: "stage immersive 沉浸 舞台 全屏 主画布",
        },
        PaletteCommand {
            id: CommandId::SelectScene(LyricStyle::Nebbia),
            title: "场景 · 雾笺手写",
            subtitle: "在窗雾上逐笔写出歌词",
            shortcut: "",
            keywords: "nebbia scene 雾笺 雨窗 手写 场景 歌词",
        },
        PaletteCommand {
            id: CommandId::SelectScene(LyricStyle::Roma),
            title: "场景 · 罗马",
            subtitle: "沿红绸走过拱廊，从石阶上的光斑仰望穹顶",
            shortcut: "",
            keywords: "roma rome 罗马 石刻 拱廊 碑铭 场景 歌词",
        },
        PaletteCommand {
            id: CommandId::SelectScene(LyricStyle::Monet),
            title: "场景 · 莫奈",
            subtitle: "穿过夏日花田，从一朵虞美人走到红伞下",
            shortcut: "",
            keywords: "monet 莫奈 花园 花田 红伞 印象派 光影 场景 歌词",
        },
        PaletteCommand {
            id: CommandId::SelectScene(LyricStyle::Album),
            title: "场景 · 专辑取色",
            subtitle: "封面的颜色落在唱片上，纸张撕开的缺口化成飞燕",
            shortcut: "",
            keywords: "album color 专辑 取色 封面 色谱 场景 歌词",
        },
        PaletteCommand {
            id: CommandId::SelectScene(LyricStyle::Mad),
            title: "场景 · MAD",
            subtitle: "破格 · 从专辑封面取色，逐字切分、放大与重组",
            shortcut: "",
            keywords: "MAD mad 破格 动态排版 专辑取色 音乐 文字 场景 歌词",
        },
        PaletteCommand {
            id: CommandId::SelectScene(LyricStyle::Coast),
            title: "场景 · 海风电车",
            subtitle: "从晴空下的海边道口，乘电车驶入晚霞",
            shortcut: "",
            keywords: "coast sea wind train 海风电车 海边 道口 动画 场景 歌词",
        },
        #[cfg(all(windows, feature = "cinema-preview"))]
        PaletteCommand {
            id: CommandId::SelectScene(LyricStyle::Orbit),
            title: "场景 · 星轨纸页",
            subtitle: "跟随歌声在字间移动，重音处点亮星轨",
            shortcut: "",
            keywords: "orbit 星轨纸页 星轨 纸页 逐字 排版 镜头 动画 场景 歌词",
        },
        #[cfg(all(windows, feature = "cinema-preview"))]
        PaletteCommand {
            id: CommandId::SelectScene(LyricStyle::Journal),
            title: "场景 · 构筑手稿",
            subtitle: "建筑线稿随歌声展开，歌词沿透视线落笔",
            shortcut: "",
            keywords: "构筑手稿 建筑 线稿 结构线 透视 素描 封面取色 sketch architecture journal travel scrapbook 旅行手账 旅行手帐 日记 拼贴 手写 逐字 排版 场景 歌词",
        },
        PaletteCommand {
            id: CommandId::SelectScene(LyricStyle::Scroll),
            title: "场景 · 经典滚动",
            subtitle: "逐行跟唱，滚动浏览整首歌词",
            shortcut: "",
            keywords: "scroll 经典 滚动 场景 歌词",
        },
        PaletteCommand {
            id: CommandId::ToggleExclusiveOutput,
            title: if exclusive {
                "切换为 WASAPI 共享模式"
            } else {
                "切换为 WASAPI 独占模式"
            },
            subtitle: "切换输出模式，实际采样率和处理步骤可在信号链中查看",
            shortcut: "",
            keywords: "wasapi exclusive shared 独占 共享 音频 输出",
        },
        PaletteCommand {
            id: CommandId::ToggleTheme,
            title: if state.theme_light {
                "切换深色玻璃主题"
            } else {
                "切换浅色玻璃主题"
            },
            subtitle: "切换全局光学液态玻璃浅色 / 深色外观",
            shortcut: "",
            keywords: "theme dark light 深色 浅色 主题 外观",
        },
        PaletteCommand {
            id: CommandId::ListeningTools,
            title: "睡眠定时与 A–B 循环",
            subtitle: "按分钟、歌曲或专辑停止，重复练习本地片段",
            shortcut: "G",
            keywords: "定时 睡眠 停止 定时关闭 ab a-b 循环 复读 sleep timer loop",
        },
        PaletteCommand {
            id: CommandId::Studio(crate::state::studio::Section::Today),
            title: "今日推荐与混合漫游",
            subtitle: "从本地与多个在线平台挑选，开启连续漫游",
            shortcut: "",
            keywords: "daily mix radio 每日 混合漫游",
        },
        PaletteCommand {
            id: CommandId::Studio(crate::state::studio::Section::Saved),
            title: "本机收藏",
            subtitle: "在同一条队列播放本地和在线收藏",
            shortcut: "",
            keywords: "heart saved 我喜欢 收藏",
        },
        PaletteCommand {
            id: CommandId::Studio(crate::state::studio::Section::Related),
            title: "相似歌曲",
            subtitle: "从当前歌曲寻找相关曲目与同歌手作品",
            shortcut: "",
            keywords: "similar 推荐 相似 歌手",
        },
        PaletteCommand {
            id: CommandId::Studio(crate::state::studio::Section::Report),
            title: "听歌报告",
            subtitle: "查看常听歌手、曲风、音源和时段",
            shortcut: "",
            keywords: "report 统计 歌手 时长 周报 年报",
        },
        PaletteCommand {
            id: CommandId::History,
            title: "最近播放",
            subtitle: "浏览本机的播放历史，点击歌曲重新播放",
            shortcut: "",
            keywords: "history recent 听歌记录 最近播放 播放历史 队列",
        },
        #[cfg(windows)]
        PaletteCommand {
            id: CommandId::Mini,
            title: "切换迷你播放器",
            subtitle: "打开或关闭置顶的播放小窗",
            shortcut: "",
            keywords: "mini player 小窗 迷你 浮窗 置顶",
        },
        #[cfg(windows)]
        PaletteCommand {
            id: CommandId::DesktopPreferences,
            title: "桌面与快捷键",
            subtitle: "设置关闭到托盘和全局快捷键",
            shortcut: "",
            keywords: "tray hotkey desktop 托盘 后台 热键 全局快捷键",
        },
        PaletteCommand {
            id: CommandId::MusicSources,
            title: "管理音乐源",
            subtitle: "添加平台、扫码登录、切换账号与导入本地播放插件",
            shortcut: "",
            keywords: "音乐源 音源 插件 扫码 登录 账号 网易云 酷狗 qq 音乐 汽水 波点 LX js source login plugin",
        },
        PaletteCommand {
            id: CommandId::OpenAudioSettings,
            title: "打开音频设置与 10 段 EQ",
            subtitle: "管理输出设备、采样率、重采样与均衡器",
            shortcut: "",
            keywords: "settings audio device eq 设置 音频 设备",
        },
    ]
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
        .to_ascii_lowercase();
    if command_mode && needle.is_empty() {
        return cmds;
    }
    let limit = if command_mode { 10 } else { 3 };
    cmds.into_iter()
        .filter(|cmd| {
            cmd.title.to_ascii_lowercase().contains(&needle)
                || cmd.subtitle.to_ascii_lowercase().contains(&needle)
                || cmd.keywords.to_ascii_lowercase().contains(&needle)
        })
        .take(limit)
        .collect()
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
                self.apply_audio_output(cx);
            }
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
                if !crate::desktop::available(cx) {
                    self.show_toast("请在日常播放器中使用桌面功能",self.palette().text_muted,cx);
                } else if id == CommandId::Mini {
                    crate::desktop::toggle_mini(window,cx);
                } else {
                    crate::desktop::open_settings(cx);
                }
            }
            CommandId::MusicSources => {
                self.open_sound_preferences(window, cx);
                self.settings_section=5;
                self.reveal_device_profiles=false;
                self.profile_name_input=None;
                cx.notify();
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
                    "快捷指令（输入 > 查看全部）"
                } else {
                    "快捷指令"
                }),
        );
        for (idx, cmd) in commands.into_iter().enumerate() {
            let cmd_id = cmd.id;
            let row = gpui::div()
                .id(ElementId::Name(format!("hub:cmd:{idx}").into()))
                .w_full()
                .h(px(40.0))
                .px(px(9.0))
                .gap(px(10.0))
                .flex()
                .items_center()
                .rounded(px(forma_ui::RadiusScale::CONTROL))
                .cursor_pointer()
                .hover(move |s| s.bg(rgb(palette.surface_hover)))
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.execute_palette_command(cmd_id, window, cx);
                }))
                .child(Icon::builtin(match cmd_id {
                    CommandId::Atlas => IconKind::Disc,
                    CommandId::Workshop | CommandId::TogglePlayerLyrics => IconKind::Lyrics,
                    CommandId::Clips | CommandId::ToggleAcousticConsole => IconKind::WaveScan,
                    CommandId::MusicSources => IconKind::Disc,
                    CommandId::OpenAudioSettings => IconKind::Sliders,
                    CommandId::History => IconKind::Queue,
                    CommandId::Studio(_) => IconKind::Playlist,
                    _ => IconKind::Sparkles,
                }, 15., palette.accent).into_element())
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
                            .rounded(px(forma_ui::RadiusScale::CHIP))
                            .bg(rgb(palette.surface_hover))
                            .text_size(px(10.5))
                            .text_color(rgb(palette.text_muted))
                            .child(cmd.shortcut),
                    )
                });
            col = col.child(row);
        }
        Some(col.into_any_element())
    }
}

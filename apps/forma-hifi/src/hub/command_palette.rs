//! Unified Ctrl+K Global Command Palette: blends high-value quick actions
//! (Glass-Etched Acoustics, curated scenes, WASAPI output, theme, audio settings)
//! directly into the existing search modal.

use forma_ui::{Icon, IconKind};
use gpui::{prelude::*, px, rgb, AnyElement, Context, ElementId};

use crate::lyrics_page::LyricStyle;
use crate::state::AppState;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CommandId {
    ToggleAcousticConsole,
    ToggleImmersiveStage,
    SelectScene(LyricStyle),
    ToggleExclusiveOutput,
    ToggleTheme,
    OpenAudioSettings,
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
            shortcut: "",
            keywords: "stage immersive 沉浸 舞台 全屏 主画布",
        },
        PaletteCommand {
            id: CommandId::SelectScene(LyricStyle::Nebbia),
            title: "场景：雾笺雨窗 · 逐笔手写",
            subtitle: "雨夜雾窗水珠 + 真实笔顺逐笔书写",
            shortcut: "",
            keywords: "nebbia scene 雾笺 雨窗 手写 场景 歌词",
        },
        PaletteCommand {
            id: CommandId::SelectScene(LyricStyle::Claddagh3D),
            title: "场景：3D 丝带星环",
            subtitle: "星环光轨与立体歌词透视",
            shortcut: "",
            keywords: "3d claddagh 丝带 星环 场景 歌词",
        },
        PaletteCommand {
            id: CommandId::SelectScene(LyricStyle::Depth3D),
            title: "场景：3D 空间纵深 · 光廊",
            subtitle: "透视光廊、分层照明与纵深歌词",
            shortcut: "",
            keywords: "3d depth 空间 折跃 场景 歌词",
        },
        PaletteCommand {
            id: CommandId::ToggleExclusiveOutput,
            title: if exclusive {
                "切换为 WASAPI 共享模式"
            } else {
                "切换为 WASAPI 独占模式"
            },
            subtitle: "直通 DAC 比特精确输出 / 系统混音共享",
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
                self.select_stage_scene(style, cx);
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
            CommandId::OpenAudioSettings => {
                self.open_canvas_page(3, cx);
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
                .rounded(px(7.0))
                .cursor_pointer()
                .hover(move |s| s.bg(rgb(palette.surface_hover)))
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.execute_palette_command(cmd_id, window, cx);
                }))
                .child(Icon::builtin(IconKind::Sparkles, 13.0, palette.accent).into_element())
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
                            .rounded(px(5.0))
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

//! Account adapters and user-provided playback scripts have different trust
//! boundaries. Keep QR sign-in, switching and script activation separate.
use super::*;
use crate::music_sources::{Adapter, CATALOG, Disconnect};
use crate::source_plugins::Command;

fn platform(p: ControlPalette, a: Adapter, detail: impl Into<String>) -> gpui::Div {
    div()
        .min_w_0()
        .flex_1()
        .flex()
        .items_center()
        .gap(px(10.))
        .child(
            div()
                .size(px(34.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(11.))
                .bg(rgb(a.color))
                .text_color(rgb(0xffffff))
                .text_size(px(16.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(a.mark),
        )
        .child(
            div()
                .min_w_0()
                .flex_1()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .truncate()
                        .text_size(px(14.))
                        .text_color(rgb(p.text))
                        .font_weight(FontWeight::MEDIUM)
                        .child(a.name),
                )
                .child(note(p, detail).truncate()),
        )
}

fn row() -> gpui::Div {
    div()
        .w_full()
        .min_w_0()
        .flex()
        .items_center()
        .gap(px(9.))
        .justify_between()
}

fn action(id: impl Into<String>, label: &'static str, tint: bool, disabled: bool) -> Button {
    Button::new(ElementId::Name(id.into().into()), label)
        .variant(if tint {
            ButtonVariant::Tinted
        } else {
            ButtonVariant::Secondary
        })
        .disabled(disabled)
        .pill()
}

impl AppState {
    pub(super) fn source_preferences(
        &mut self,
        width: f32,
        p: ControlPalette,
        m: ControlMetrics,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let active = self.sources.current();
        let busy = self.sources.pending.is_some();
        let mut current = group(p, IconKind::Disc, "当前音源");
        if let Some(a) = active {
            let detail = if busy {
                "正在退出…".to_string()
            } else if self.login_confirmed {
                self.online_home
                    .as_ref()
                    .map(|h| h.nickname.clone())
                    .filter(|n| !n.is_empty())
                    .unwrap_or_else(|| "已登录".into())
            } else if self.login_status.starts_with("正在检查") {
                self.login_status.clone()
            } else {
                "未登录".into()
            };
            let auth = action(
                "source:auth",
                if self.login_confirmed {
                    "同步歌单"
                } else {
                    "扫码登录"
                },
                true,
                busy || self.sources.sync.running(),
            )
            .focus(&self.focus.get("source.auth", cx))
            .on_click(cx.listener(|s, _, _, cx| {
                if s.login_confirmed {
                    s.refresh_login(cx)
                } else {
                    s.open_login(cx)
                }
            }))
            .into_element(p, m);
            current = current.child(row().child(platform(p, a, detail)).child(auth));
            if let Some(kind) = self.sources.confirm {
                let remove = kind == Disconnect::Remove;
                let question = if remove {
                    "移除将退出当前平台账号。下载到本机的歌曲会保留。"
                } else {
                    "退出后，可再次扫码登录。其他平台的账号会保留。"
                };
                current = current.child(note(p, question)).child(
                    actions()
                        .child(
                            action("source:cancel", "取消", false, false)
                                .on_click(cx.listener(|s, _, _, cx| {
                                    s.sources.confirm = None;
                                    cx.notify();
                                }))
                                .into_element(p, m),
                        )
                        .child(
                            action(
                                "source:confirm",
                                if remove {
                                    "确认移除"
                                } else {
                                    "确认退出"
                                },
                                true,
                                false,
                            )
                            .on_click(cx.listener(move |s, _, _, cx| s.disconnect_source(kind, cx)))
                            .into_element(p, m),
                        ),
                );
            } else {
                let mut controls = actions().child(
                    action("source:search", "搜索歌曲", false, busy)
                        .on_click(cx.listener(|s, _, _, cx| s.search_source(cx)))
                        .into_element(p, m),
                );
                if self.login_confirmed {
                    controls = controls.child(
                        action("source:logout", "退出登录", false, busy)
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.disconnect_source(Disconnect::Logout, cx)
                            }))
                            .into_element(p, m),
                    );
                }
                controls = controls.child(
                    action("source:remove", "移除音源", false, busy)
                        .on_click(
                            cx.listener(|s, _, _, cx| s.disconnect_source(Disconnect::Remove, cx)),
                        )
                        .into_element(p, m),
                );
                current = current.child(controls);
            }
            if let Some(sync_note) = self.sources.sync.note() {
                current = current.child(note(p, sync_note));
            }
        } else {
            current = current.child(note(p, "添加一个平台即可开始搜索。本地曲库可照常使用。"));
        }
        if let Some(message) = &self.sources.message {
            current = current.child(note(p, message.clone()));
        }

        let mut added = group(p, IconKind::Playlist, "已添加");
        let mut other_count = 0;
        for a in self
            .sources
            .selection
            .added
            .iter()
            .filter_map(|id| crate::music_sources::find(id))
        {
            if a.id == self.sources.active() {
                continue;
            }
            other_count += 1;
            added = added.child(
                row()
                    .child(platform(
                        p,
                        a,
                        self.sources
                            .last_account
                            .get(a.id)
                            .map(String::as_str)
                            .unwrap_or(match a.id {
                                "netease" => "网易云音乐 App 扫码",
                                "qishui" => "抖音 App 扫码",
                                "qq" => "QQ 音乐 App 扫码",
                                "kugou" => "酷狗音乐 App 扫码",
                                _ => "波点音乐 App 扫码",
                            }),
                    ))
                    .child(
                        action(format!("source:switch:{}", a.id), "切换", false, busy)
                            .on_click(cx.listener(move |s, _, _, cx| s.select_source(a.id, cx)))
                            .into_element(p, m),
                    ),
            );
        }
        let mut catalog = group(p, IconKind::Plus, "添加音乐源").child(note(
            p,
            "添加后自动切换音源。各平台分别登录，切换时保留播放队列。",
        ));
        let mut count = 0;
        for a in CATALOG {
            if self.sources.selection.added.iter().any(|s| s == a.id) {
                continue;
            }
            count += 1;
            catalog = catalog.child(
                row()
                    .child(platform(
                        p,
                        a,
                        if a.id == "netease" {
                            "扫码登录 · 私人漫游"
                        } else if a.id == "qishui" {
                            "抖音 App 扫码"
                        } else {
                            "App 扫码登录"
                        },
                    ))
                    .child(
                        action(format!("source:add:{}", a.id), "添加", true, busy)
                            .on_click(cx.listener(move |s, _, _, cx| s.select_source(a.id, cx)))
                            .into_element(p, m),
                    ),
            );
        }
        let mut panels = column().child(current);
        if other_count > 0 {
            panels = panels.child(added);
        }
        if count > 0 {
            panels = panels.child(catalog);
        }
        let plugins = self.source_plugin_settings(p, m, cx);
        let mut discovery = group(p, IconKind::Playlist, "多平台联动");
        for (key, title, value) in [
            (
                "source:combine",
                "默认聚合搜索",
                self.sources.selection.combined_search,
            ),
            (
                "source:relay",
                "中断时切换同一录音",
                self.sources.selection.relay,
            ),
            (
                "source:lyrics",
                "跨平台匹配歌词",
                self.sources.selection.richer_lyrics,
            ),
        ] {
            let control = PillSwitch::new(key.into(), value, &self.focus.get(key, cx))
                .label(title)
                .reduced_motion(self.reduced)
                .on_toggle(move |s: &mut Self, on, _, cx| {
                    match key {
                        "source:combine" => s.sources.selection.combined_search = on,
                        "source:relay" => s.sources.selection.relay = on,
                        _ => s.sources.selection.richer_lyrics = on,
                    }
                    s.persist_sources();
                    cx.notify();
                })
                .into_element(p, m, cx);
            discovery = discovery.child(item(p, title, control));
        }
        discovery=discovery.child(note(p,"仅使用已添加的平台。开启后，搜索词或歌曲名、歌手可能发送给这些平台。试听片段不会触发换源。"));
        let quality = group(p, IconKind::WaveScan, "在线音质")
            .child(
                ChipGroup::new(
                    "source:quality".into(),
                    "在线音质",
                    Vec::from(ONLINE_QUALITIES.map(|(q, label)| {
                        Chip::new(
                            label,
                            self.online_quality == q,
                            cx.listener(move |s: &mut Self, _: &ClickEvent, _, cx| {
                                s.online_quality = q;
                                s.save_settings();
                                cx.notify();
                            }),
                        )
                    })),
                )
                .selection(ChipSelection::Single)
                .compact(true)
                .into_element(p, m),
            )
            .child(note(p, "实际可用音质取决于音乐源和账号权限。"));
        pair(
            width,
            panels,
            column().child(discovery).child(quality).child(plugins),
        )
    }

    fn source_plugin_settings(
        &mut self,
        p: ControlPalette,
        m: ControlMetrics,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let busy = self.sources.plugin_busy;
        let mut card = group(p, IconKind::FolderPlus, "播放插件").child(note(
            p,
            "导入本地 LX 脚本，为网易云、QQ 音乐或酷狗解析播放地址。平台账号仍通过扫码登录。",
        ));
        if let Some(file) = self.sources.pending_file.clone() {
            let filename = file
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            card=card.child(div().text_size(px(14.)).truncate().text_color(rgb(p.text)).child(filename))
                .child(note(p,"导入时会运行脚本。脚本可联网并获取歌曲信息，请只导入信任的文件。新插件默认停用。"))
                .child(actions().child(action("source:file:cancel","取消",false,busy)
                    .on_click(cx.listener(|s,_,_,cx|{s.sources.pending_file=None;cx.notify();})).into_element(p,m))
                    .child(action("source:file:confirm","信任并导入",true,busy)
                    .on_click(cx.listener(move|s,_,_,cx|s.plugin_action(Command::Import(file.clone()),cx))).into_element(p,m)));
        } else {
            card = card.child(
                actions()
                    .child(
                        action(
                            "source:import",
                            if busy {
                                "处理中…"
                            } else {
                                "导入 .js 插件"
                            },
                            true,
                            busy,
                        )
                        .focus(&self.focus.get("source.import", cx))
                        .on_click(cx.listener(|s, _, window, cx| s.pick_source_plugin(window, cx)))
                        .into_element(p, m),
                    )
                    .child(note(p, "单个文件 ≤ 2 MB")),
            );
        }
        if let Some(message) = &self.sources.plugins.message {
            card = card.child(note(p, message.clone()));
        }
        let testsong = self
            .now_online
            .as_ref()
            .and_then(|_| self.current_online_song())
            .or_else(|| self.saved_online().first().cloned());
        let count = self.sources.plugins.plugins.len();
        if count > 0 {
            card = card.child(note(
                p,
                "从上往下依次尝试已启用的插件。测试只解析地址，不播放。",
            ));
            if let Some(song) = &testsong {
                card = card.child(note(
                    p,
                    format!(
                        "测试曲目 · {} · {}",
                        crate::catalog::short(&song.provider),
                        song.title
                    ),
                ));
            } else {
                card = card.child(note(p, "播放或收藏一首在线歌曲后可测试。"));
            }
        }
        for (order, plugin) in self.sources.plugins.plugins.clone().into_iter().enumerate() {
            let enabled = plugin.enabled;
            let deleting = self.sources.removing_plugin.as_ref() == Some(&plugin.id);
            let key = plugin.id;
            let id = key.clone();
            let mut controls = actions();
            if deleting {
                controls = controls.child(
                    action(format!("source:{key}:cancel"), "取消", false, busy)
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.sources.removing_plugin = None;
                            cx.notify();
                        }))
                        .into_element(p, m),
                );
            } else {
                controls = controls.child(
                    action(
                        format!("source:{key}:toggle"),
                        if enabled { "停用" } else { "启用" },
                        !enabled,
                        busy,
                    )
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.plugin_action(
                            Command::Enable {
                                id: id.clone(),
                                enabled: !enabled,
                            },
                            cx,
                        )
                    }))
                    .into_element(p, m),
                );
            }
            if !deleting {
                let probe = key.clone();
                let sample = testsong.clone();
                controls = controls.child(
                    action(
                        format!("source:{key}:probe"),
                        "测试",
                        false,
                        busy || !enabled || sample.is_none(),
                    )
                    .on_click(cx.listener(move |s, _, _, cx| {
                        if let Some(song) = sample.clone() {
                            s.plugin_action(
                                Command::Probe {
                                    id: probe.clone(),
                                    song,
                                    quality: s.online_quality,
                                },
                                cx,
                            );
                        }
                    }))
                    .into_element(p, m),
                );
                if count > 1 {
                    for (label, delta) in [("上移", -1isize), ("下移", 1)] {
                        let index = order.checked_add_signed(delta).filter(|i| *i < count);
                        let origin = key.clone();
                        controls = controls.child(
                            action(
                                format!("source:{key}:{delta}"),
                                label,
                                false,
                                busy || index.is_none(),
                            )
                            .on_click(cx.listener(move |s, _, _, cx| {
                                if let Some(index) = index {
                                    s.plugin_action(
                                        Command::Move {
                                            id: origin.clone(),
                                            index,
                                        },
                                        cx,
                                    );
                                }
                            }))
                            .into_element(p, m),
                        );
                    }
                }
            }
            controls = controls.child(
                action(
                    format!("source:{key}:remove"),
                    if deleting { "确认移除" } else { "移除" },
                    false,
                    busy,
                )
                .on_click(cx.listener(move |s, _, _, cx| {
                    if deleting {
                        s.plugin_action(Command::Remove(key.clone()), cx);
                    } else {
                        s.sources.removing_plugin = Some(key.clone());
                        cx.notify();
                    }
                }))
                .into_element(p, m),
            );
            card = card
                .child(
                    row()
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .truncate()
                                .text_size(px(14.))
                                .text_color(rgb(p.text))
                                .child(format!("{:02}   {}", order + 1, plugin.name)),
                        )
                        .child(note(p, if enabled { "已启用" } else { "已停用" })),
                )
                .child(note(p, plugin.detail))
                .child(controls);
        }
        card
    }
}

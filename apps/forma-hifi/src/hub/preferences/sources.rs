//! Account adapters and user-provided playback scripts have different trust
//! boundaries. Keep QR sign-in, switching and script activation separate.
use super::*;
use crate::music_sources::{Adapter, CATALOG, Disconnect};
use crate::source_plugins::Command;

fn platform(p: ControlPalette, a: Adapter, detail: impl Into<String>, compact: bool) -> gpui::Div {
    div()
        .min_w_0()
        .flex_1()
        .flex()
        .items_center()
        .gap(px(10.))
        .child(
            div()
                .size(px(if compact { 28. } else { 32. }))
                .flex_none()
                .relative()
                .flex()
                .items_center()
                .justify_center()
                .child(continuous_background(RadiusScale::CONTROL, rgb(a.color)))
                .text_color(rgb(0xffffff))
                .text_size(px(15.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(tr(
                    a.mark,
                    match a.id {
                        "netease" => "N",
                        "qishui" => "Q",
                        "bodian" => "B",
                        _ => a.mark,
                    },
                )),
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
                        .child(if compact { a.display_short() } else { a.display_name() }),
                )
                .child(note(p, detail).line_height(px(16.)).line_clamp(2).text_ellipsis()),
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
}

impl AppState {
    // No probes, credentials or account changes. Use only responses already
    // received by the last search, and the local queue and catalog.
    fn source_activity(
        &self,
        a: Adapter,
        p: ControlPalette,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        let tasks = self
            .downloads
            .tasks
            .iter()
            .filter(|t| t.spec.target.provider() == a.id)
            .count();
        let local = self
            .offline
            .items
            .iter()
            .filter(|item| item.provider == a.id)
            .count();
        let failed = self.results.failure(a.id).is_some();
        let answered = self.results.levels.contains_key(a.id);
        if tasks == 0 && local == 0 && !answered && !failed {
            return None;
        }
        let mut details = actions();
        if answered || failed {
            details = details.child(
                note(
                    p,
                    if failed {
                        tr("上次搜索失败", "Last search failed")
                    } else {
                        tr("上次搜索已响应", "Last search answered")
                    },
                )
                .when(failed, |n| n.text_color(rgb(p.error))),
            );
        }
        for (offline, count, label) in [
            (false, tasks, tr("下载任务", "Tasks")),
            (true, local, tr("离线音乐", "Offline")),
        ] {
            if count == 0 {
                continue;
            }
            details = details.child(
                Button::new(
                    format!("source:downloads:{}:{offline}", a.id).into(),
                    format!("{label} · {count}"),
                )
                .variant(ButtonVariant::Ghost)
                .trailing_icon(IconSource::builtin(IconKind::ChevronRight))
                .on_click(cx.listener(move |s, _, w, cx| {
                    s.open_source_downloads(a.id, offline, cx);
                    s.focus.get("downloads.view", cx).focus(w, cx);
                }))
                .into_animated_element(p, self.metrics(), self.reduced)
                .aria_label(format!("{} · {label} · {count}", a.display_name()))
                .px(px(8.))
                .py(px(5.))
                .text_size(px(12.)),
            );
        }
        Some(self.pref_row(&format!("activity-{}", a.id), cx).child(details))
    }

    pub(super) fn source_preferences(
        &mut self,
        width: f32,
        p: ControlPalette,
        m: ControlMetrics,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let active = self.sources.current();
        let busy = self.sources.pending.is_some();
        let card = card_width(width);
        let compact = card < if crate::i18n::wide() { 405. } else { 325. };
        let stack_auth = card < if crate::i18n::wide() { 350. } else { 248. };
        let mut current = group(p, IconKind::Disc, tr("当前音源", "Current source"));
        if let Some(a) = active {
            let detail = if busy {
                tr("正在退出…", "Signing out…").to_string()
            } else if self.login_confirmed {
                self.online_home
                    .as_ref()
                    .map(|h| h.nickname.clone())
                    .filter(|n| !n.is_empty())
                    .unwrap_or_else(|| tr("已登录", "Signed in").into())
            } else if self.login_status == tr("正在检查登录状态…", "Checking sign-in status…")
                || self.login_status.starts_with("正在检查")
                || self.login_status.starts_with("Checking")
            {
                tr("正在检查登录状态…", "Checking sign-in…").to_owned()
            } else {
                tr("未登录", "Signed out").into()
            };
            let auth = action(
                "source:auth",
                if self.login_confirmed {
                    tr("同步歌单", "Sync playlists")
                } else {
                    tr("扫码登录", "Scan to sign in")
                },
                true,
                busy || self.sources.sync.running(),
            )
            .variant(ButtonVariant::Elevated)
            .focus(&self.focus.get("source.auth", cx))
            .on_click(cx.listener(|s, _, _, cx| {
                if s.login_confirmed {
                    s.refresh_login(cx)
                } else {
                    s.open_login(cx)
                }
            }))
            .into_animated_element(p, m, self.reduced)
            .flex_none()
            .when(compact, |d| d.px(px(9.)).text_size(px(12.)));
            let account = platform(p, a, detail, compact);
            current = current.child(self.pref_row("auth", cx).child(if stack_auth {
                column().gap(px(6.)).child(account.flex_none().w_full()).child(auth.self_start())
            } else {
                row().child(account).child(auth)
            }));
            if let Some(kind) = self.sources.confirm {
                let remove = kind == Disconnect::Remove;
                let question = if remove {
                    tr(
                        "移除将退出当前平台账号。下载到本机的歌曲会保留。",
                        "Removing this source signs you out. Downloaded tracks stay on this device.",
                    )
                } else {
                    tr(
                        "退出后，可再次扫码登录。其他平台的账号会保留。",
                        "Scan the code to sign in again. Other services stay signed in.",
                    )
                };
                current = current.child(note(p, question)).child(self.pref_row("confirm", cx).child(
                    actions()
                        .child(
                            action("source:cancel", tr("取消", "Cancel"), false, false)
                                .focus(&self.focus.get("source.cancel", cx))
                                .on_click(cx.listener(move |s, _, w, cx| {
                                    s.sources.confirm = None;
                                    let back = if remove { "source.remove" } else { "source.logout" };
                                    s.focus.get(back, cx).focus(w, cx);
                                    cx.notify();
                                }))
                                .into_animated_element(p, m, self.reduced),
                        )
                        .child(
                            action(
                                "source:confirm",
                                if remove {
                                    tr("确认移除", "Confirm removal")
                                } else {
                                    tr("确认退出", "Sign out")
                                },
                                false,
                                false,
                            )
                            .on_click(cx.listener(move |s, _, _, cx| s.disconnect_source(kind, cx)))
                            .into_animated_element(p, m, self.reduced)
                            .text_color(rgb(p.error)),
                        ),
                ));
            } else {
                let mut controls = actions().child(
                    action(
                        "source:search",
                        tr("搜索歌曲", "Search tracks"),
                        false,
                        busy,
                    )
                    .leading_icon(IconSource::builtin(IconKind::Search), 14.)
                    .on_click(cx.listener(move |s, _, _, cx| s.search_source(a.id, cx)))
                    .into_animated_element(p, m, self.reduced),
                );
                if self.login_confirmed {
                    controls = controls.child(
                        action("source:logout", tr("退出登录", "Sign out"), false, busy)
                            .variant(ButtonVariant::Ghost)
                            .focus(&self.focus.get("source.logout", cx))
                            .on_click(cx.listener(|s, _, w, cx| {
                                s.disconnect_source(Disconnect::Logout, cx);
                                if s.sources.confirm.is_some() {
                                    s.focus.get("source.cancel", cx).focus(w, cx);
                                }
                            }))
                            .into_animated_element(p, m, self.reduced),
                    );
                }
                controls = controls.child(
                    action(
                        "source:remove",
                        tr("移除音源", "Remove source"),
                        false,
                        busy,
                    )
                    .variant(ButtonVariant::Ghost)
                    .focus(&self.focus.get("source.remove", cx))
                    .on_click(cx.listener(|s, _, w, cx| {
                        s.disconnect_source(Disconnect::Remove, cx);
                        if s.sources.confirm.is_some() {
                            s.focus.get("source.cancel", cx).focus(w, cx);
                        }
                    }))
                    .into_animated_element(p, m, self.reduced),
                );
                current = current
                    .child(self.pref_row("actions", cx).child(controls))
                    .children(self.source_activity(a, p, cx));
            }
            if let Some(sync_note) = self.sources.sync.note() {
                current = current.child(note(p, sync_note));
            }
        } else {
            current = current.child(note(
                p,
                tr(
                    "添加一个平台即可开始搜索。本地曲库可照常使用。",
                    "Add a service to search online. Your local library is always available.",
                ),
            ));
        }
        if let Some(message) = &self.sources.message {
            current = current.child(note(p, message.clone()));
        }

        let mut added = group(p, IconKind::Playlist, tr("已添加", "Added sources")).child(note(
            p,
            tr(
                "点搜索可单独查找该平台的歌曲，不切换当前账号。",
                "Search a service without switching the active account.",
            ),
        ));
        let mut other_count = 0;
        for a in self
            .sources
            .selection
            .ranked()
            .iter()
            .filter_map(|id| crate::music_sources::find(id))
        {
            if a.id == self.sources.active() {
                continue;
            }
            other_count += 1;
            let line = row()
                .child(platform(
                    p,
                    a,
                    self.sources
                        .account_label(a.id)
                        .as_deref()
                        .unwrap_or(match a.id {
                            "netease" => tr("网易云音乐 App 扫码", "Scan with NetEase Cloud Music"),
                            "qishui" => tr("抖音 App 扫码", "Scan with Douyin"),
                            "qq" => tr("QQ 音乐 App 扫码", "Scan with QQ Music"),
                            "kugou" => tr("酷狗音乐 App 扫码", "Scan with KuGou"),
                            _ => tr("波点音乐 App 扫码", "Scan with Bodian Music"),
                        }),
                    compact,
                ))
                .child(
                    action(
                        format!("source:search:{}", a.id),
                        tr("搜索歌曲", "Search tracks"),
                        false,
                        busy,
                    )
                    .variant(ButtonVariant::Ghost)
                    .with_icon(IconSource::builtin(IconKind::Search), 14.)
                    .square(true)
                    .on_click(cx.listener(move |s, _, _, cx| s.search_source(a.id, cx)))
                    .into_animated_element(p, m, self.reduced)
                    .aria_label(format!("{} · {}", tr("搜索歌曲", "Search tracks"), a.display_name()))
                    .size(px(32.))
                    .flex_none(),
                )
                .child(
                    action(
                        format!("source:switch:{}", a.id),
                        tr("切换", "Switch"),
                        false,
                        busy,
                    )
                    .on_click(cx.listener(move |s, _, _, cx| s.select_source(a.id, cx)))
                    .into_animated_element(p, m, self.reduced)
                    .aria_label(format!("{} · {}", tr("切换", "Switch"), a.display_name()))
                    .flex_none()
                    .px(px(10.))
                    .py(px(5.)),
                );
            added = added.child(
                column()
                    .gap(px(5.))
                    .child(self.pref_row(&format!("added-{}", a.id), cx).child(line))
                    .children(self.source_activity(a, p, cx)),
            );
        }
        let mut catalog = group(p, IconKind::Plus, tr("添加音乐源", "Add a source")).child(note(
            p,
            tr("添加后自动切换音源。各平台分别登录，切换时保留播放队列。", "Forma switches to a new source when you add it. Sign in to each service separately. Switching keeps the queue."),
        ));
        let mut count = 0;
        for a in CATALOG {
            if self.sources.selection.added.iter().any(|s| s == a.id) {
                continue;
            }
            count += 1;
            let line = row()
                .child(platform(
                    p,
                    a,
                    if a.id == "netease" {
                        tr("扫码登录 · 私人漫游", "QR sign-in · Personal radio")
                    } else if a.id == "qishui" {
                        tr("抖音 App 扫码", "Scan with Douyin")
                    } else {
                        tr("App 扫码登录", "Scan in the app")
                    },
                    compact,
                ))
                .child(
                    action(
                        format!("source:add:{}", a.id),
                        tr("添加", "Add"),
                        true,
                        busy,
                    )
                    .on_click(cx.listener(move |s, _, _, cx| s.select_source(a.id, cx)))
                    .into_animated_element(p, m, self.reduced)
                    .aria_label(format!("{} · {}", tr("添加", "Add"), a.display_name()))
                    .flex_none()
                    .px(px(10.))
                    .py(px(5.)),
                );
            catalog = catalog.child(
                column()
                    .gap(px(5.))
                    .child(self.pref_row(&format!("add-{}", a.id), cx).child(line))
                    .children(self.source_activity(a, p, cx)),
            );
        }
        let mut panels = column().child(current);
        if other_count > 0 {
            let fixed = self.sources.selection.ordered;
            let mut order = group(p, IconKind::Playlist, tr("音源优先级", "Source priority"))
                .child(note(p, if fixed {
                    tr("搜索、收藏和自动切换按以下顺序选用同一录音。手动首选优先。", "This order applies to matches in search, Favorites and automatic switching. Your manual picks come first.")
                } else {
                    tr("默认优先当前音源。置顶或调整顺序后，搜索、收藏和自动切换会按固定顺序选用同一录音。", "Current source first by default. Pin or move a source to fix the order for search, Favorites and automatic switching.")
                }));
            let ranked = self.sources.selection.ranked();
            for (i, source) in ranked
                .iter()
                .filter_map(|id| crate::music_sources::find(id))
                .enumerate()
            {
                let id = source.id;
                let name = source.display_short();
                order = order.child(self.pref_row(&format!("rank-{i}"), cx).child(
                        row()
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(13.))
                                    .text_color(rgb(p.text))
                                    .child(format!("{}    {name}", i + 1)),
                            )
                            .child(
                                actions()
                                    .flex_none()
                                    .gap(px(3.))
                                    .child(
                                        action(
                                            format!("source:pin:{id}"),
                                            if i == 0 && fixed {
                                                tr("已置顶", "Pinned")
                                            } else {
                                                tr("置顶", "Pin first")
                                            },
                                            i == 0 && fixed,
                                            busy || i == 0 && fixed,
                                        )
                                        .on_click(cx.listener(move |s, _, _, cx| {
                                            s.position_source(id, 0, cx)
                                        }))
                                        .into_animated_element(p, m, self.reduced)
                                        .px(px(8.))
                                        .py(px(5.))
                                        .text_size(px(12.)),
                                    )
                                    .child(
                                        action(
                                            format!("source:raise:{id}"),
                                            tr("上移", "Move up"),
                                            false,
                                            busy || i == 0,
                                        )
                                        .variant(ButtonVariant::Ghost)
                                        .with_icon(IconSource::builtin(IconKind::ChevronUp), 14.)
                                        .square(true)
                                        .on_click(cx.listener(move |s, _, _, cx| {
                                            s.change_source_priority(Some(id), cx)
                                        }))
                                        .into_animated_element(p, m, self.reduced)
                                        .aria_label(format!("{} · {name}", tr("上移", "Move up")))
                                        .size(px(32.)),
                                    )
                                    .child(
                                        action(
                                            format!("source:lower:{id}"),
                                            tr("下移", "Move down"),
                                            false,
                                            busy || i + 1 == ranked.len(),
                                        )
                                        .variant(ButtonVariant::Ghost)
                                        .with_icon(IconSource::builtin(IconKind::ChevronDown), 14.)
                                        .square(true)
                                        .on_click(cx.listener(move |s, _, _, cx| {
                                            s.position_source(id, i + 1, cx)
                                        }))
                                        .into_animated_element(p, m, self.reduced)
                                        .aria_label(format!("{} · {name}", tr("下移", "Move down")))
                                        .size(px(32.)),
                                    ),
                            ),
                    ));
            }
            if fixed {
                order = order.child(self.pref_row("reset", cx).child(
                    actions().child(
                        action(
                            "source:reset-order",
                            tr("恢复当前音源优先", "Prefer current source"),
                            false,
                            busy,
                        )
                        .on_click(cx.listener(|s, _, _, cx| s.change_source_priority(None, cx)))
                        .into_animated_element(p, m, self.reduced),
                    ),
                ));
            }
            panels = panels.child(added).child(order);
        }
        if count > 0 {
            panels = panels.child(catalog);
        }
        let plugins = self.source_plugin_settings(p, m, cx);
        let mut discovery = group(p, IconKind::Playlist, tr("多平台联动", "Across services"));
        for (key, title, value) in [
            (
                "source:combine",
                tr("默认聚合搜索", "Search all sources by default"),
                self.sources.selection.combined_search,
            ),
            (
                "source:relay",
                tr("中断时切换同一录音", "Switch sources if playback stops"),
                self.sources.selection.relay,
            ),
            (
                "source:lyrics",
                tr("跨平台匹配歌词", "Match lyrics across services"),
                self.sources.selection.richer_lyrics,
            ),
        ] {
            let control = PillSwitch::new(key.into(), value, &self.focus.get(key, cx))
                .label(title)
                .large(large_switches(width))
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
            discovery = discovery.child(self.pref_row(key, cx).child(item(p, title, control)));
        }
        discovery=discovery.child(note(p,tr("仅使用已添加的平台。开启后，搜索词或歌曲名、歌手可能发送给这些平台。试听片段不会触发换源。", "Only added services are used. They may receive search terms, track titles or artist names. Previews never trigger a source switch.")));
        let quality = group(p, IconKind::WaveScan, tr("在线音质", "Streaming quality"))
            .child(self.streaming_quality_keys("source:quality", width, p, m, window, cx))
            .child(note(
                p,
                tr(
                    "实际可用音质取决于音乐源和账号权限。",
                    "Available quality depends on the service and your account.",
                ),
            ));
        pair(
            width,
            panels,
            column().child(discovery).child(self.pref_row("quality", cx).child(quality)).child(plugins),
        )
    }

    fn source_plugin_settings(
        &mut self,
        p: ControlPalette,
        m: ControlMetrics,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let busy = self.sources.plugin_busy;
        let mut card = group(p, IconKind::FolderPlus, tr("播放插件", "Playback plugins")).child(note(
            p,
            tr("导入本地 LX 脚本，为网易云、QQ 音乐或酷狗解析播放地址。平台账号仍通过扫码登录。", "Import a local LX script to look up playback URLs for NetEase, QQ Music or KuGou. Use a QR code to sign in."),
        ));
        if let Some(file) = self.sources.pending_file.clone() {
            let filename = file
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            card=card.child(div().text_size(px(14.)).truncate().text_color(rgb(p.text)).child(filename))
                .child(note(p,tr("导入时会运行脚本。脚本可联网并获取歌曲信息，请只导入信任的文件。新插件默认停用。", "Scripts run on import and may access the internet and track information. Only import trusted files. New plugins start disabled.")))
                .child(self.pref_row("plugin-confirm", cx).child(
                    actions()
                        .child(
                            action("source:file:cancel", tr("取消", "Cancel"), false, busy)
                                .on_click(cx.listener(|s, _, w, cx| {
                                    s.sources.pending_file = None;
                                    s.focus.get("source.import", cx).focus(w, cx);
                                    cx.notify();
                                }))
                                .into_animated_element(p, m, self.reduced),
                        )
                        .child(
                            action("source:file:confirm", tr("信任并导入", "Trust and import"), true, busy)
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    s.plugin_action(Command::Import(file.clone()), cx)
                                }))
                                .into_animated_element(p, m, self.reduced),
                        ),
                ));
        } else {
            card = card.child(self.pref_row("plugin-import", cx).child(
                actions()
                    .child(
                        action(
                            "source:import",
                            if busy {
                                tr("处理中…", "Working…")
                            } else {
                                tr("导入 .js 插件", "Import .js plugin")
                            },
                            true,
                            busy,
                        )
                        .focus(&self.focus.get("source.import", cx))
                        .leading_icon(IconSource::builtin(IconKind::FolderPlus), 14.)
                        .on_click(cx.listener(|s, _, window, cx| s.pick_source_plugin(window, cx)))
                        .into_animated_element(p, m, self.reduced),
                    )
                    .child(note(p, tr("单个文件 ≤ 2 MB", "Max 2 MB per file"))),
            ));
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
                tr("从上往下依次尝试已启用的插件。测试只解析地址，不播放。", "Enabled plugins are tried from top to bottom. Test checks the URL without playing audio."),
            ));
            if let Some(song) = &testsong {
                card = card.child(note(
                    p,
                    crate::ui_format!(
                        "测试曲目 · {} · {}",
                        "Test track · {} · {}",
                        crate::catalog::short(&song.provider),
                        song.title
                    ),
                ));
            } else {
                card = card.child(note(
                    p,
                    tr(
                        "播放或收藏一首在线歌曲后可测试。",
                        "Play or favorite an online track to enable testing.",
                    ),
                ));
            }
        }
        for (order, plugin) in self.sources.plugins.plugins.clone().into_iter().enumerate() {
            let enabled = plugin.enabled;
            let deleting = self.sources.removing_plugin.as_ref() == Some(&plugin.id);
            let key = plugin.id.clone();
            let id = key.clone();
            let mut controls = actions();
            if deleting {
                controls = controls.child(
                    action(
                        format!("source:{key}:cancel"),
                        tr("取消", "Cancel"),
                        false,
                        busy,
                    )
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.sources.removing_plugin = None;
                        cx.notify();
                    }))
                    .into_animated_element(p, m, self.reduced),
                );
            } else {
                controls = controls.child(
                    action(
                        format!("source:{key}:toggle"),
                        if enabled {
                            tr("停用", "Disable")
                        } else {
                            tr("启用", "Enable")
                        },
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
                    .into_animated_element(p, m, self.reduced),
                );
            }
            if !deleting {
                let probe = key.clone();
                let sample = testsong.clone();
                controls = controls.child(
                    action(
                        format!("source:{key}:probe"),
                        tr("测试", "Test"),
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
                    .into_animated_element(p, m, self.reduced),
                );
                if count > 1 {
                    for (label, delta, icon) in [
                        (tr("上移", "Move up"), -1isize, IconKind::ChevronUp),
                        (tr("下移", "Move down"), 1, IconKind::ChevronDown),
                    ] {
                        let index = order.checked_add_signed(delta).filter(|i| *i < count);
                        let origin = key.clone();
                        controls = controls.child(
                            action(
                                format!("source:{key}:{delta}"),
                                label,
                                false,
                                busy || index.is_none(),
                            )
                            .variant(ButtonVariant::Ghost)
                            .with_icon(IconSource::builtin(icon), 14.)
                            .square(true)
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
                            .into_animated_element(p, m, self.reduced)
                            .aria_label(format!("{label} · {}", plugin.display_name()))
                            .size(px(32.)),
                        );
                    }
                }
            }
            controls = controls.child(
                action(
                    format!("source:{key}:remove"),
                    if deleting {
                        tr("确认移除", "Confirm removal")
                    } else {
                        tr("移除", "Remove")
                    },
                    false,
                    busy,
                )
                .variant(ButtonVariant::Ghost)
                .on_click(cx.listener(move |s, _, _, cx| {
                    if deleting {
                        s.plugin_action(Command::Remove(key.clone()), cx);
                    } else {
                        s.sources.removing_plugin = Some(key.clone());
                        cx.notify();
                    }
                }))
                .into_animated_element(p, m, self.reduced)
                .when(deleting && !busy, |d| d.text_color(rgb(p.error))),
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
                                .child(format!("{:02}   {}", order + 1, plugin.display_name())),
                        )
                        .child(note(
                            p,
                            if enabled {
                                tr("已启用", "Enabled")
                            } else {
                                tr("已停用", "Disabled")
                            },
                        )),
                )
                .child(note(p, plugin.display_detail()))
                .child(self.pref_row(&format!("plugin-{order}"), cx).child(controls));
        }
        card
    }
}

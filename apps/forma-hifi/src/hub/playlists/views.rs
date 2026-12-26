use forma_ui::ControlFeedback as _;
use super::*;

#[derive(Clone)]
struct Drag {
    row: usize,
    title: String,
    palette: ControlPalette,
}
impl Render for Drag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(12.))
            .py(px(8.))
            .rounded(px(10.))
            .bg(rgb(self.palette.accent))
            .text_color(rgb(self.palette.on_accent))
            .text_size(px(13.))
            .child(self.title.clone())
    }
}

fn row() -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .min_w_0()
        .flex_none()
}
fn col() -> gpui::Div {
    div().flex().flex_col().gap(px(8.)).min_h_0().min_w_0()
}
fn label(s: impl Into<String>, color: u32) -> gpui::Div {
    div()
        .text_size(px(12.))
        .text_color(rgb(color))
        .min_w_0()
        .truncate()
        .child(s.into())
}

fn cover(path: &Option<PathBuf>, p: ControlPalette) -> gpui::Div {
    let frame = div()
        .size(px(56.))
        .flex_none()
        .rounded(px(12.))
        .overflow_hidden()
        .bg(rgb(p.surface))
        .flex()
        .items_center()
        .justify_center();
    if let Some(path) = path {
        frame.child(
            gpui::img(path.clone())
                .size_full()
                .object_fit(gpui::ObjectFit::Cover),
        )
    } else {
        frame.child(Icon::builtin(IconKind::Playlist, 23., p.accent).into_element())
    }
}

impl AppState {
    fn pl_button(
        &self,
        id: &'static str,
        title: &'static str,
        active: bool,
        enabled: bool,
        cx: &mut Context<Self>,
        f: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> AnyElement {
        Button::new(id.into(), title)
            .variant(if active {
                ButtonVariant::Tinted
            } else {
                ButtonVariant::Secondary
            })
            .disabled(!enabled)
            .on_click(cx.listener(move |s, _, w, cx| {
                cx.stop_propagation();
                f(s, w, cx)
            }))
            .into_animated_element(self.palette(), self.metrics(), self.reduced)
            .text_size(px(12.))
            .py(px(6.))
            .px(px(if crate::i18n::wide() { 8. } else { 10. }))
            .flex_none()
            .into_any_element()
    }

    pub(crate) fn render_playlist_manager(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(m) = &self.playlist_manager else {
            return div().into_any_element();
        };
        let p = self.palette();
        let ready = self.can_save_collection(cx);
        let browsing = m.editor.is_none() && m.mode == Mode::Browse;
        let title = if let Some(e) = &m.editor {
            if e.rules.is_some() {
                t("智能歌单规则", "Smart playlist rules")
            } else if e.create {
                t("新建歌单", "New playlist")
            } else {
                t("编辑歌单", "Edit playlist")
            }
        } else {
            match m.mode {
                Mode::Copy => t("添加到歌单", "Add to playlist"),
                Mode::Repair => t("修复歌单", "Repair playlist"),
                _ => t("歌单管理", "Playlists"),
            }
        };
        let head = row()
            .flex_wrap()
            .child(
                div()
                    .text_size(px(20.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(div().flex_1())
            .when(browsing, |d| {
                d.child(self.pl_button(
                    "mgr:new",
                    if m.selected.is_empty() {
                        t("新建歌单", "New playlist")
                    } else {
                        t("选中另存", "Save selection")
                    },
                    true,
                    ready,
                    cx,
                    |s, _, cx| s.playlist_edit(true, false, cx),
                ))
                .child(
                    self.pl_button("mgr:smart", t("智能歌单", "Smart playlist"), false, ready, cx, |s, _, cx| {
                        s.playlist_edit(true, true, cx)
                    }),
                )
                .child(self.pl_button(
                    "mgr:import",
                    t("导入 M3U / M3U8", "Import M3U / M3U8"),
                    false,
                    ready,
                    cx,
                    |s, w, cx| s.playlist_import(w, cx),
                ))
            })
            .when(m.editor.is_some(), |d| {
                d.child(self.pl_button(
                    "mgr:save",
                    t("保存", "Save"),
                    true,
                    ready
                        || matches!(m.source, Source::Local(_))
                            && !m.editor.as_ref().unwrap().create,
                    cx,
                    |s, _, cx| s.playlist_submit(cx),
                ))
            })
            .child(self.pl_button(
                "mgr:back",
                if browsing { t("关闭", "Close") } else { t("返回", "Back") },
                false,
                true,
                cx,
                |s, _, cx| s.playlist_back(cx),
            ));
        let body = if let Some(e) = &m.editor {
            self.playlist_form(e, cx)
        } else {
            match m.mode {
                Mode::Repair => self.playlist_repair_panel(cx),
                Mode::Copy => self.playlist_destinations(m, cx),
                Mode::ConfirmRemove | Mode::ConfirmDelete => {
                    let remove = m.mode == Mode::ConfirmRemove;
                    col()
                        .flex_1()
                        .justify_center()
                        .items_center()
                        .child(if remove {
                            crate::ui_format!(
                                "从「{}」移除选中的 {} 首歌曲？", "Remove the selection from “{0}” ({1} selected)?",
                                m.list.name,
                                m.selected.len()
                            )
                        } else {
                            crate::ui_format!("删除歌单「{}」？", "Delete “{}”?", m.list.name)
                        })
                        .child(label(t("保留原始音频文件和收藏记录", "Your files and favorites will be kept"), p.text_muted))
                        .child(
                            row()
                                .child(self.pl_button(
                                    "mgr:no",
                                    t("取消", "Cancel"),
                                    false,
                                    true,
                                    cx,
                                    |s, _, cx| s.playlist_back(cx),
                                ))
                                .child(self.pl_button(
                                    "mgr:yes",
                                    t("确认", "Confirm"),
                                    true,
                                    true,
                                    cx,
                                    move |s, _, cx| {
                                        if remove {
                                            s.playlist_remove(cx)
                                        } else {
                                            s.playlist_commit(None, cx)
                                        }
                                    },
                                )),
                        )
                        .into_any_element()
                }
                Mode::Browse => div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .gap(px(14.))
                    .child(self.playlist_nav(m, cx))
                    .child(self.playlist_tracks(m, ready, cx))
                    .into_any_element(),
            }
        };
        div()
            .id("mgr:sheet")
            .track_focus(&self.focus.get("mgr.sheet", cx))
            .absolute()
            .inset_0()
            .occlude()
            .bg(rgba(0x080c156e))
            .flex()
            .items_center()
            .justify_center()
            .p(px(12.))
            .child(
                col()
                    .relative()
                    .gap(px(16.))
                    .size_full()
                    .max_w(px(1060.))
                    .max_h(px(760.))
                    .rounded(px(22.))
                    .p(px(19.))
                    .text_color(rgb(p.text))
                    .text_size(px(13.))
                    .overflow_hidden()
                    .child(
                        GlassSheet::new("mgr:surface".into(), GlassTier::Sheet)
                            .material_config(self.surfaces.sheet(SurfaceTarget::Library, self.reduced))
                            .backdrop(self.surface_backdrop(self.immersive.stage_visible()))
                            .radius(22.)
                            .background(p),
                    )
                    .child(head)
                    .child(body),
            )
            .into_any_element()
    }

    fn playlist_nav(&self, m: &Manager, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette();
        let mut groups = BTreeMap::new();
        for (i, list) in self.saved_playlists().0.iter().enumerate() {
            let kind = if list.rules.is_some() {
                t("智能", "Smart")
            } else {
                t("混合", "Mixed")
            };
            groups
                .entry(list.folder.clone())
                .or_insert_with(Vec::new)
                .push((Source::Saved(i), list.name.clone(), kind));
        }
        for list in &self.playlist_store.playlists {
            groups.entry(list.folder.clone()).or_default().push((
                Source::Local(list.id.clone()),
                list.name.clone(),
                t("本地", "Local"),
            ));
        }
        let tile = |source: Source,
                    title: String,
                    kind: &'static str,
                    cx: &mut Context<Self>| {
            let active = source == m.source;
            let motion = ReliefMotion::default();
            let ink = if active { p.text } else { p.glass_text_muted() };
            let caption = row()
                .w_full()
                .text_size(px(12.))
                .child(div().flex_1().min_w_0()
                    .when(active, |d| d.font_weight(FontWeight::SEMIBOLD))
                    .child(motion.lettering(title.clone(), ink, p)))
                .child(div().flex_none().text_size(px(10.))
                    .child(motion.lettering(kind, p.text_muted, p)));
            // Folder expansion changes display positions without changing the source.
            let id = match &source {
                Source::Saved(i) => format!("mgr:saved:{i}"),
                Source::Local(id) => format!("mgr:local:{id}"),
                Source::Library => "mgr:library".into(),
                Source::Favorites => "mgr:favorites".into(),
                Source::Pending => "mgr:pending".into(),
            };
            row()
                .id(ElementId::Name(id.into()))
                .relative()
                .role(gpui::Role::Button)
                .aria_label(title)
                .aria_selected(active)
                .tab_index(0)
                .w_full()
                .h(px(34.))
                .px(px(9.))
                .rounded(px(8.))
                .cursor_pointer()
                .focus_visible(move |d| d.bg(rgb(p.focus_ring).opacity(0.15)))
                .relief_feedback(p, active, self.reduced, ReliefKind::Inscription, motion.clone())
                .child(motion.wrap(caption))
                .on_click(cx.listener(move |s, _, _, cx| s.playlist_select(source.clone(), cx)))
        };
        let mut nav = col()
            .gap(px(3.))
            .id("mgr:sidebar")
            .overflow_y_scroll()
            .w_full()
            .flex_1()
            .p(px(7.))
            .rounded(px(14.))
            .child(tile(Source::Library, t("本地曲库", "Library").into(), "", cx))
            .child(tile(Source::Favorites, t("本机收藏", "Favorites").into(), "", cx))
            .child(tile(Source::Pending, t("当前待播", "Up next").into(), "", cx))
            .child(div().h(px(1.)).flex_none().my(px(6.)).bg(rgb(p.text).opacity(0.09)));
        for (folder, lists) in groups {
            if !folder.is_empty() {
                let folded = m.folded.contains(&folder);
                let name = folder.clone();
                let motion = ReliefMotion::default();
                let title = format!("{} {name}", if folded { "›" } else { "⌄" });
                let caption = row()
                    .w_full()
                    .text_size(px(12.))
                    .child(Icon::builtin(IconKind::Folder, 14., p.accent)
                        .relief(motion.clone(), p).into_element())
                    .child(motion.lettering(title, p.text_muted, p));
                nav = nav.child(
                    row()
                        .id(ElementId::Name(format!("mgr:folder:{folder}").into()))
                        .relative()
                        .role(gpui::Role::Button)
                        .aria_label(folder.clone())
                        .aria_expanded(!folded)
                        .tab_index(0)
                        .rounded(px(8.))
                        .focus_visible(move |d| d.bg(rgb(p.focus_ring).opacity(0.15)))
                        .relief_feedback(p, false, self.reduced, ReliefKind::Inscription, motion.clone())
                        .px(px(6.))
                        .h(px(28.))
                        .cursor_pointer()
                        .child(motion.wrap(caption))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            if let Some(m) = &mut s.playlist_manager {
                                if !m.folded.remove(&name) {
                                    m.folded.insert(name.clone());
                                }
                                cx.notify();
                            }
                        })),
                );
                if folded {
                    continue;
                }
            }
            for (source, name, kind) in lists {
                nav = nav.child(tile(source, name, kind, cx));
            }
        }
        // Keep the recess fixed as the folders scroll through it.
        div()
            .relative()
            .flex()
            .flex_col()
            .flex_none()
            .min_h_0()
            .w(px((self.vw * 0.2).clamp(116., 220.)))
            .child(forma_ui::instrument_panel(p, 14., self.surfaces.get(SurfaceTarget::Library)))
            .child(nav)
            .into_any_element()
    }

    fn playlist_mode(&mut self, mode: Mode, cx: &mut Context<Self>) {
        if let Some(m) = &mut self.playlist_manager {
            m.mode = mode;
            cx.notify();
        }
    }

    fn playlist_tracks(&self, m: &Manager, ready: bool, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette();
        let enabled = ready || matches!(m.source, Source::Local(_));
        let has_rows = !m.rows.is_empty();
        let has_selection = !m.selected.is_empty();
        let all = has_rows && m.selected.len() == m.rows.len();
        let can_drag = enabled && !m.read_only() && m.search.read(cx).value().trim().is_empty();
        let hint = if !m.list.description.is_empty() {
            m.list.description.as_str()
        } else if m.list.rules.is_some() {
            t("按规则生成 · 重新打开时更新", "Rule-based · Updates when reopened")
        } else if can_drag {
            t("点击多选 · 拖动行可调整顺序", "Click to select · Drag to reorder")
        } else {
            t("点击多选后可另存或添加到歌单", "Select tracks to save or add to a playlist")
        };
        m.search.update(cx, |input, cx| {
            input.set_palette(p, cx);
            input.set_surface(forma_ui::SurfaceMaterial::CeramicMatte, self.reduced, cx);
            input.set_placeholder(t("搜索歌名、歌手、专辑", "Title, artist or album"), cx);
        });
        let title = match &m.source {
            Source::Library => t("本地曲库", "Library"),
            Source::Favorites => t("本机收藏", "Favorites"),
            Source::Pending => t("当前待播", "Up next"),
            _ => &m.list.name,
        };
        let header = row()
            .child(cover(&m.list.cover, p))
            .child(
                col()
                    .flex_1()
                    .gap(px(3.))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(17.))
                            .truncate()
                            .child(title.to_owned()),
                    )
                    .child(label(
                        format!("{} · {hint}", crate::i18n::tracks(m.list.tracks.len())),
                        p.text_muted,
                    )),
            )
            .when(m.source.writable(), |d| {
                d.child(self.pl_button(
                    "mgr:edit",
                    if m.list.rules.is_some() {
                        t("编辑规则", "Edit rules")
                    } else {
                        t("编辑", "Edit")
                    },
                    false,
                    enabled,
                    cx,
                    |s, _, cx| s.playlist_edit(false, false, cx),
                ))
                .child(self.pl_button(
                    "mgr:delete",
                    t("删除", "Delete"),
                    false,
                    enabled,
                    cx,
                    |s, _, cx| s.playlist_mode(Mode::ConfirmDelete, cx),
                ))
            });
        let actions = row()
            .flex_wrap()
            .child(self.pl_button(
                "mgr:play",
                if has_selection {
                    t("播放所选", "Play selected")
                } else {
                    t("播放全部", "Play all")
                },
                true,
                has_rows,
                cx,
                |s, _, cx| {
                    if let Some(m) = &s.playlist_manager {
                        s.playlist_play(m.selection(), true, cx)
                    }
                },
            ))
            .child(self.pl_button(
                "mgr:queue",
                t("加入队尾", "Queue"),
                false,
                has_rows,
                cx,
                |s, _, cx| {
                    if let Some(m) = &s.playlist_manager {
                        s.playlist_play(m.selection(), false, cx)
                    }
                },
            ))
            .child(self.pl_button(
                "mgr:copy",
                t("添加到歌单", "Add to playlist"),
                false,
                ready && has_rows,
                cx,
                |s, _, cx| s.playlist_mode(Mode::Copy, cx),
            ))
            .child(self.pl_button(
                "mgr:export",
                t("导出 M3U / M3U8", "Export M3U / M3U8"),
                false,
                has_rows,
                cx,
                |s, w, cx| s.playlist_export(w, cx),
            ))
            .when(
                matches!(m.source, Source::Saved(_)) && !m.read_only(),
                |d| {
                    d.child(self.pl_button(
                        "mgr:repair",
                        t("修复", "Repair"),
                        false,
                        ready && !m.list.tracks.is_empty(),
                        cx,
                        |s, _, cx| s.playlist_mode(Mode::Repair, cx),
                    ))
                },
            );
        let select = row()
            .flex_wrap()
            .child(m.search.clone())
            .child(self.pl_button(
                "mgr:all",
                if all { t("取消全选", "Deselect all") } else { t("全选", "Select all") },
                all,
                has_rows,
                cx,
                move |s, _, cx| {
                    if let Some(m) = &mut s.playlist_manager {
                        m.selected = if all {
                            Default::default()
                        } else {
                            m.rows.iter().copied().collect()
                        };
                        cx.notify()
                    }
                },
            ))
            .child(label(
                crate::ui_format!("已选 {} / {}", "{} / {} selected", m.selected.len(), m.rows.len()),
                p.text_muted,
            ))
            .when(!m.read_only() && has_selection, |d| {
                d.child(self.pl_button(
                    "mgr:remove",
                    t("移除所选", "Remove selected"),
                    false,
                    enabled,
                    cx,
                    |s, _, cx| s.playlist_mode(Mode::ConfirmRemove, cx),
                ))
            });
        let tracks = if !has_rows {
            let msg = if !m.list.tracks.is_empty() {
                t("没有匹配的歌曲", "No matching songs")
            } else if m.list.rules.is_some() {
                t("暂无符合条件的歌曲，可编辑规则调整范围", "No matches. Try changing your rules.")
            } else {
                t("从左侧选择曲目，再使用「添加到歌单」", "Select tracks on the left, then choose Add to playlist")
            };
            label(msg, p.text_muted).mt(px(20.)).into_any_element()
        } else {
            uniform_list(
                "mgr:tracks",
                m.rows.len(),
                cx.processor(move |s, range: Range<usize>, w, cx| {
                    range
                        .filter_map(|i| s.playlist_row(i, can_drag, w, cx))
                        .collect()
                }),
            )
            .track_scroll(&m.scroll)
            .with_sizing_behavior(ListSizingBehavior::Auto)
            .min_h_0()
            .w_full()
            .flex_1()
            .into_any_element()
        };
        col()
            .flex_1()
            .gap(px(10.))
            .child(header)
            .child(actions)
            .child(select)
            .child(tracks)
            .into_any_element()
    }

    fn playlist_row(
        &self,
        row_num: usize,
        drag: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let m = self.playlist_manager.as_ref()?;
        let &i = m.rows.get(row_num)?;
        let track = m.list.tracks.get(i)?;
        let p = self.palette();
        let (title, artist, kind) = if let Some(pick) = self.pick(track) {
            let kind = if pick.local.is_some() {
                t("本地", "Local")
            } else {
                crate::music_sources::name(pick.provider())
            };
            (pick.title, pick.artist, kind)
        } else if let QueueTrack::Local(path, _) = track {
            (
                path.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
                path.display().to_string(),
                t("未入库", "Missing"),
            )
        } else {
            return None;
        };
        let checked = m.selected.contains(&i);
        let id = ElementId::Name(format!("mgr:track:{}:{i}:{title}", m.list.name).into());
        // Keep the existing single tab stop on the row. Let GPUI discard
        // its handle when the virtual list stops rendering this recording.
        let focus = w.with_global_id(id.clone(), |key, w| {
            w.with_element_state(key, |old: Option<gpui::FocusHandle>, _| {
                let focus = old.unwrap_or_else(|| cx.focus_handle().tab_stop(true));
                (focus.clone(), focus)
            })
        });
        let motion = ReliefMotion::default();
        let drag_title = if checked && m.selected.len() > 1 {
            crate::ui_format!("移动 {} 首歌曲", "Moving {} tracks", m.selected.len())
        } else {
            title.chars().take(26).collect()
        };
        Some(
            row()
                .id(id)
                .relative()
                .role(gpui::Role::CheckBox)
                .aria_label(format!("{title} · {artist}"))
                .aria_toggled(if checked { gpui::Toggled::True } else { gpui::Toggled::False })
                .track_focus(&focus)
                .tab_index(0)
                .h(px(46.))
                .rounded(px(9.))
                .px(px(9.))
                .w_full()
                .cursor_pointer()
                .focus_visible(move |d| d.bg(rgb(p.focus_ring).opacity(0.15)))
                .relief_feedback_with_focus(
                    p,
                    checked,
                    self.reduced,
                    ReliefKind::Inscription,
                    motion.clone(),
                    &focus,
                )
                .child(forma_ui::Checkbox::<Self>::mark(p, motion, checked).size(px(16.)))
                .child(
                    label(format!("{:02}", i + 1), p.text_muted)
                        .w(px(32.))
                        .flex_none(),
                )
                .child(
                    col()
                        .gap_0()
                        .flex_1()
                        .child(label(title, p.text).text_size(px(13.)))
                        .child(label(artist, p.text_muted).text_size(px(11.))),
                )
                .child(label(kind, p.text_muted).flex_none())
                .on_click(cx.listener(move |s, _, _, cx| {
                    if let Some(m) = &mut s.playlist_manager {
                        if !m.selected.remove(&i) {
                            m.selected.insert(i);
                        }
                        cx.notify();
                    }
                }))
                .when(drag, |d| {
                    d.child(label("≡", p.text_muted).text_size(px(18.)).cursor_move())
                        .on_drag(
                            Drag {
                                row: i,
                                title: drag_title,
                                palette: p,
                            },
                            |data, _, _, cx| cx.new(|_| data.clone()),
                        )
                        .drag_over::<Drag>(move |style, _, _, _| {
                            style
                                .bg(rgb(p.surface_pressed))
                                .border_b_2()
                                .border_color(rgb(p.accent))
                        })
                        .on_drop(cx.listener(move |s, data: &Drag, _, cx| {
                            s.playlist_move(data.row, i, cx)
                        }))
                })
                .into_any_element(),
        )
    }

    fn playlist_form(&self, e: &Editor, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette();
        let mut form = col()
            .id("mgr:form")
            .overflow_y_scroll()
            .flex_1()
            .gap(px(12.))
            .child(
                row()
                    .child(cover(&e.cover, p))
                    .child(self.pl_button(
                        "mgr:cover",
                        t("选择封面", "Choose cover"),
                        true,
                        true,
                        cx,
                        |s, w, cx| s.playlist_cover(w, cx),
                    ))
                    .when(e.cover.is_some(), |d| {
                        d.child(self.pl_button(
                            "mgr:unset",
                            t("恢复默认", "Reset"),
                            false,
                            true,
                            cx,
                            |s, _, cx| {
                                if let Some(e) =
                                    s.playlist_manager.as_mut().and_then(|m| m.editor.as_mut())
                                {
                                    e.cover = None;
                                    cx.notify();
                                }
                            },
                        ))
                    }),
            );
        let label_width = if crate::i18n::wide() { 88. } else { 69. };
        for (title, hint, input) in [
            (t("歌单名称", "Playlist name"), t("歌单名称", "Playlist name"), &e.name),
            (t("简介", "Description"), t("简介（选填）", "Description (optional)"), &e.description),
            (t("文件夹", "Folder"), t("输入文件夹名创建或归类，留空移出", "Folder name, or leave blank to remove"), &e.folder),
        ] {
            input.update(cx, |i, cx| {
                i.set_palette(p, cx);
                i.set_surface(forma_ui::SurfaceMaterial::CeramicMatte, self.reduced, cx);
                i.set_placeholder(hint, cx);
                i.set_width((self.vw - 85. - label_width).clamp(140., 480.), cx);
            });
            form = form.child(
                row()
                    .child(label(title, p.text_muted).w(px(label_width)))
                    .child(input.clone()),
            );
        }
        if let Some(r) = e.rules {
            let toggle = |id, title, active, change: fn(&mut Rules), cx: &mut Context<Self>| {
                self.pl_button(id, title, active, true, cx, move |s, _, cx| {
                    if let Some(r) = s
                        .playlist_manager
                        .as_mut()
                        .and_then(|m| m.editor.as_mut())
                        .and_then(|e| e.rules.as_mut())
                    {
                        change(r);
                        cx.notify();
                    }
                })
            };
            form=form.child(label(t("同时满足以下条件 · 高亮表示启用", "Match all highlighted rules"),p.text))
                .child(row().flex_wrap()
                    .child(toggle("mgr:recent",t("最近 30 天收藏", "Liked in last 30 days"),r.recent,|r|r.recent=!r.recent,cx))
                    .child(toggle("mgr:hq",t("无损音质", "Lossless"),r.lossless,|r|r.lossless=!r.lossless,cx))
                    .child(toggle("mgr:started",t("尚未听完", "Unfinished"),r.unfinished,|r|r.unfinished=!r.unfinished,cx)))
                .child(label(t("语种按歌名文字估计，纯汉字日语歌名可能无法识别", "Title-based. Japanese titles using only kanji may be missed."),p.text_muted))
                .child(row().flex_wrap()
                    .child(toggle("mgr:any",t("不限", "Any"),r.language==Language::Any,|r|r.language=Language::Any,cx))
                    .child(toggle("mgr:ja",t("日语 · 假名", "Kana"),r.language==Language::Kana,|r|r.language=Language::Kana,cx))
                    .child(toggle("mgr:zh",t("汉字", "Han"),r.language==Language::Han,|r|r.language=Language::Han,cx))
                    .child(toggle("mgr:ko",t("韩文", "Hangul"),r.language==Language::Hangul,|r|r.language=Language::Hangul,cx))
                    .child(toggle("mgr:latin",t("拉丁字母", "Latin"),r.language==Language::Latin,|r|r.language=Language::Latin,cx)))
                .child(div().text_color(rgb(p.text_muted)).text_size(px(12.)).child(t("收藏日期从本版开始记录。无损以本地音频信息为准。尚未听完按最近一次有播放进度、未完成的记录筛选。", "Like dates are recorded from this version onward. Lossless uses local file metadata. Unfinished checks the last saved playback position.")));
        } else if e.create
            && let Some(m) = &self.playlist_manager
        {
            form = form.child(label(
                crate::ui_format!("新歌单将包含 {} 首已选歌曲", "Tracks in this playlist · {}", m.selected.len()),
                p.text_muted,
            ));
        }
        form.into_any_element()
    }

    fn playlist_destinations(&self, m: &Manager, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette();
        let mut choices = col()
            .id("mgr:dest")
            .flex_1()
            .overflow_y_scroll()
            .child(label(
                t("选择一个普通歌单，歌曲将按当前顺序追加", "Choose a regular playlist to append tracks in their current order"),
                p.text_muted,
            ))
            .child(row().child(self.pl_button(
                "mgr:newcopy",
                t("新建并添加", "Create and add"),
                true,
                true,
                cx,
                |s, _, cx| {
                    if let Some(m) = &mut s.playlist_manager {
                        if m.selected.is_empty() {
                            m.selected.extend(m.rows.iter().copied());
                        }
                        m.mode = Mode::Browse;
                    }
                    s.playlist_edit(true, false, cx);
                },
            )));
        let destination = |motion: &ReliefMotion, folder: &str, title: &str, count: usize| {
            row()
                .w_full()
                .text_size(px(12.))
                .child(motion.lettering(folder, p.text_muted, p))
                .child(div().flex_1().min_w_0().child(motion.lettering(title, p.text, p)))
                .child(motion.lettering(format!("{}  ＋", crate::i18n::tracks(count)), p.text_muted, p))
        };
        for (i, dest) in self.saved_playlists().0.iter().enumerate() {
            if dest.rules.is_some() || m.source == Source::Saved(i) {
                continue;
            }
            let motion = ReliefMotion::default();
            let caption = destination(&motion, &dest.folder, &dest.name, dest.tracks.len());
            choices = choices.child(
                row()
                    .id(ElementId::Name(format!("mgr:copy-to:{i}:{}", dest.name).into()))
                    .relative()
                    .role(gpui::Role::Button)
                    .aria_label(crate::ui_format!("添加到 {}", "Add to {}", dest.name))
                    .tab_index(0)
                    .p(px(10.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .focus_visible(move |d| d.bg(rgb(p.focus_ring).opacity(0.15)))
                    .relief_feedback(p, false, self.reduced, ReliefKind::Inscription, motion.clone())
                    .child(motion.wrap(caption))
                    .on_click(cx.listener(move |s, _, _, cx| s.playlist_copy(i, cx))),
            );
        }
        let local = |i: &usize| matches!(m.list.tracks.get(*i), Some(QueueTrack::Local(..)));
        if (m.selected.is_empty() && m.rows.iter().all(local))
            || (!m.selected.is_empty() && m.selected.iter().all(local))
        {
            for dest in &self.playlist_store.playlists {
                let id = dest.id.clone();
                if m.source == Source::Local(id.clone()) {
                    continue;
                }
                let motion = ReliefMotion::default();
                let caption = destination(&motion, t("本地", "Local"), &dest.name, dest.tracks.len());
                choices = choices.child(
                    row()
                        .id(ElementId::Name(format!("mgr:local-to:{id}").into()))
                        .relative()
                        .role(gpui::Role::Button)
                        .aria_label(crate::ui_format!("添加到 {}", "Add to {}", dest.name))
                        .tab_index(0)
                        .p(px(10.))
                        .rounded(px(8.))
                        .cursor_pointer()
                        .focus_visible(move |d| d.bg(rgb(p.focus_ring).opacity(0.15)))
                        .relief_feedback(p, false, self.reduced, ReliefKind::Inscription, motion.clone())
                        .child(motion.wrap(caption))
                        .on_click(cx.listener(move |s, _, _, cx| s.playlist_copy_local(&id, cx))),
                );
            }
        } else if !self.playlist_store.playlists.is_empty() {
            choices = choices.child(label(t("含在线曲目，仅可添加到混合歌单", "Online tracks can only be added to mixed playlists"), p.text_muted));
        }
        choices.into_any_element()
    }
}

use super::*;
use forma_ui::{
    Button, ButtonVariant, Dialog, GlassSheet, GlassTier, IconKind, IconSource, RadiusScale,
    SurfaceMaterial,
};
use gpui::{AnyElement, ElementId, FontWeight, px, rgb, rgba};

fn action(id: &str, title: impl Into<String>, icon: IconKind) -> Button {
    Button::new(ElementId::Name(id.to_string().into()), title)
        .leading_icon(IconSource::builtin(icon), 13.)
        .variant(ButtonVariant::Secondary)
}

const PAGE: usize = 6;

impl AppState {
    pub(crate) fn maintenance_shortcuts(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette();
        let m = self.metrics();
        let count = self.maintenance.missing.len();
        div()
            .flex()
            .items_center()
            .gap(px(7.))
            .flex_wrap()
            .child(
                action("library:compare", t("多版本试听", "Compare versions"), IconKind::WaveScan)
                    .variant(ButtonVariant::Tinted)
                    .on_click(cx.listener(|s, _, _, cx| {
                        cx.stop_propagation();
                        s.open_versions(cx);
                    }))
                    .into_animated_element(p, m, self.reduced),
            )
            .child(
                action("library:album", t("专辑资料", "Album info"), IconKind::Disc)
                    .on_click(cx.listener(|s, _, _, cx| {
                        cx.stop_propagation();
                        s.open_album_info(cx);
                    }))
                    .into_animated_element(p, m, self.reduced),
            )
            .child(
                action(
                    "library:repair",
                    if count == 0 {
                        t("曲库修复", "Repair library").to_owned()
                    } else {
                        crate::ui_format!("曲库修复 · {count}", "Repair library · {count}")
                    },
                    IconKind::Folder,
                )
                .on_click(cx.listener(|s, _, _, cx| {
                    cx.stop_propagation();
                    s.open_maintenance(cx);
                }))
                .into_animated_element(p, m, self.reduced),
            )
            .into_any_element()
    }

    pub(crate) fn render_maintenance(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette();
        let m = self.metrics();
        let scanning = self.scan_rx.is_some();
        if self.maintenance.suggestions.is_none() {
            self.maintenance.suggestions = Some(
                self.maintenance
                    .missing
                    .iter()
                    .skip(self.maintenance.page * PAGE)
                    .take(PAGE)
                    .map(|source| suggest(source, &self.tracks))
                    .collect(),
            );
        }
        let ui = &self.maintenance;
        let n = ui.missing.len();
        let stat = |label: &str, value: String| {
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(4.))
                .bg(rgba(p.elevation().well_bg))
                .rounded(px(RadiusScale::TILE))
                .p(px(12.))
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(rgb(p.text_muted))
                        .child(label.to_owned()),
                )
                .child(
                    div()
                        .text_size(px(22.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(value),
                )
        };
        let note = |msg: String| {
            div()
                .text_size(px(12.))
                .text_color(rgb(p.text_muted))
                .child(msg)
        };
        let mut body = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(12.))
            .text_color(rgb(p.text))
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .w_full()
                    .child(stat(
                        t("沿用索引", "Cached"),
                        ui.report.map_or("—".into(), |r| r.0.to_string()),
                    ))
                    .child(stat(
                        t("本次读取", "Scanned"),
                        ui.report.map_or("—".into(), |r| r.1.to_string()),
                    ))
                    .child(stat(t("缺失文件", "Missing"), n.to_string())),
            );
        let mut footer = div().flex().flex_wrap().items_center().gap(px(7.));
        if let Some((old, new)) = &ui.pair {
            let path_box = |label: &str, path: &Path| {
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .child(note(label.to_owned()))
                    .child(div().text_size(px(13.)).child(path.display().to_string()))
            };
            let size_diff = ui.size_changed;
            body = body
                .child(path_box(t("原文件", "Original file"), old))
                .child(path_box(t("关联到", "Link to"), new))
                .child(note(
                    t("将迁移收藏、歌单、历史、待播、歌词校准、演出与片段。音频文件保持原样。", "Favorites, playlists, history, queue, lyric timing, scenes and clips will follow the new path. Audio files stay unchanged.").into(),
                ));
            if size_diff {
                body = body.child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(p.accent))
                        .child(t("文件大小有变化，请核对录音版本。", "File size changed. Check the recording before proceeding.")),
                );
            }
            footer = footer.child(
                Button::new("repair:commit".into(), t("确认关联", "Confirm link"))
                    .variant(ButtonVariant::Primary)
                    .disabled(scanning)
                    .on_click(cx.listener(|s, _, _, cx| {
                        cx.stop_propagation();
                        s.confirm_move(cx);
                    }))
                    .into_animated_element(p, m, self.reduced),
            );
        } else {
            let mut list = div()
                .id("repair:rows")
                .flex()
                .flex_col()
                .gap(px(7.))
                .max_h(px(
                    (self.vh - 332.).clamp(80., 245.)
                ))
                .overflow_y_scroll()
                .w_full();
            if n == 0 {
                list = list.child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .py(px(15.))
                        .child(
                            forma_ui::Icon::builtin(IconKind::CopyCheck, 24., p.accent)
                                .into_element(),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(4.))
                                .child(
                                    div()
                                        .text_size(px(15.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(if scanning {
                                            t("正在检查曲库…", "Checking library…")
                                        } else {
                                            t("当前没有缺失文件", "No missing files")
                                        }),
                                )
                                .child(note(
                                    t("移动歌曲后，添加新目录或扫描曲库，在这里确认新位置。", "After moving music, add its new folder or scan your library. Confirm the new location here.").into(),
                                )),
                        ),
                );
            } else {
                body = body.child(note(
                    t("先连接移动硬盘或添加新目录。选择文件后，请核对路径再确认。", "Connect the drive or add its new folder. Check the path before confirming.").into(),
                ));
                for (i, source) in ui
                    .missing
                    .iter()
                    .enumerate()
                    .skip(ui.page * PAGE)
                    .take(PAGE)
                {
                    let old = source.path.clone();
                    let mut row = div()
                        .flex()
                        .w_full()
                        .flex_none()
                        .items_center()
                        .gap(px(7.))
                        .py(px(6.))
                        .border_b_1()
                        .border_color(rgba(p.elevation().hairline))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w_0()
                                .gap(px(3.))
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(px(13.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .child(source.title.clone()),
                                )
                                .child(note(source.path.display().to_string()).truncate()),
                        );
                    if let Some(path) = ui
                        .suggestions
                        .as_ref()
                        .and_then(|page| page.get(i % PAGE))
                        .cloned()
                        .flatten()
                    {
                        let from = old.clone();
                        row = row.child(
                            Button::new(
                                ElementId::Name(format!("repair:suggest:{i}").into()),
                                t("核对候选", "Review match"),
                            )
                            .variant(ButtonVariant::Tinted)
                            .disabled(scanning)
                            .on_click(cx.listener(move |s, _, _, cx| {
                                cx.stop_propagation();
                                s.maintenance.preview_move(from.clone(), path.clone());
                                cx.notify();
                            }))
                            .into_animated_element(p, m, self.reduced),
                        );
                    }
                    list = list.child(
                        row.child(
                            Button::new(
                                ElementId::Name(format!("repair:browse:{i}").into()),
                                t("选择文件", "Choose file"),
                            )
                            .disabled(scanning)
                            .on_click(cx.listener(move |s, _, w, cx| {
                                cx.stop_propagation();
                                s.pick_moved_file(old.clone(), w, cx);
                            }))
                            .into_animated_element(p, m, self.reduced),
                        ),
                    );
                }
            }
            body = body.child(list);
            if n > PAGE {
                body = body.child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .items_center()
                        .justify_center()
                        .child(
                            Button::new("repair:previous".into(), t("上一页", "Previous"))
                                .disabled(ui.page == 0)
                                .on_click(cx.listener(|s, _, _, cx| {
                                    s.maintenance.page = s.maintenance.page.saturating_sub(1);
                                    s.maintenance.suggestions = None;
                                    cx.notify();
                                }))
                                .into_animated_element(p, m, self.reduced),
                        )
                        .child(note(format!("{} / {}", ui.page + 1, n.div_ceil(PAGE))))
                        .child(
                            Button::new("repair:next".into(), t("下一页", "Next"))
                                .disabled((ui.page + 1) * PAGE >= n)
                                .on_click(cx.listener(|s, _, _, cx| {
                                    s.maintenance.page += 1;
                                    s.maintenance.suggestions = None;
                                    cx.notify();
                                }))
                                .into_animated_element(p, m, self.reduced),
                        ),
                );
            }
            footer = footer
                .child(
                    action("repair:add", t("添加目录", "Add folder"), IconKind::FolderPlus)
                        .disabled(scanning)
                        .on_click(cx.listener(|s, _, w, cx| {
                            cx.stop_propagation();
                            s.pick_add_library_folder(w, cx);
                        }))
                        .into_animated_element(p, m, self.reduced),
                )
                .child(
                    action(
                        "repair:scan",
                        if scanning {
                            t("扫描中…", "Scanning…")
                        } else {
                            t("增量扫描", "Scan changes")
                        },
                        IconKind::Refresh,
                    )
                    .disabled(scanning)
                    .variant(ButtonVariant::Primary)
                    .on_click(cx.listener(|s, _, _, cx| {
                        cx.stop_propagation();
                        s.rescan_library(cx);
                    }))
                    .into_animated_element(p, m, self.reduced),
                );
        }
        if let Some(msg) = &ui.message {
            body = body.child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(p.accent))
                    .child(msg.clone()),
            );
        }
        let close = Button::new(
            "repair:close".into(),
            if ui.pair.is_some() {
                t("返回", "Back")
            } else {
                t("完成", "Done")
            },
        )
        .variant(ButtonVariant::Elevated)
        .on_click(cx.listener(|s, _, _, cx| {
            cx.stop_propagation();
            s.close_maintenance(cx);
        }))
        .into_animated_element(p, m, self.reduced);
        let focus = self.focus.get("repair:dialog", cx);
        Dialog::<Self>::new("repair:dialog".into(), t("曲库修复", "Repair library"), &focus)
            .reduced_motion(self.reduced)
            .width((self.vw - 32.).clamp(306., 620.))
            .content(body)
            .action(footer.child(close))
            .backed_glass(
                GlassSheet::new("library.repair".into(), GlassTier::Popover)
                    .material(SurfaceMaterial::DewFrost)
                    .backdrop(self.surface_backdrop(false)),
            )
            .on_close(|s, _, cx| s.close_maintenance(cx))
            .into_element(p, m, cx)
            .into_any_element()
    }
}

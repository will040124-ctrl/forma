use super::*;
use forma_ui::{
    Button, ButtonVariant, ButtonVariant::*, Dialog, GlassSheet, GlassTier, SurfaceMaterial,
};
use gpui::{
    AnyElement, Div, ElementId, FontWeight, ListSizingBehavior, px, rgb, rgba, uniform_list,
};
use std::ops::Range;

fn row() -> Div {
    div()
        .w_full()
        .flex_none()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(5.))
}

fn label(s: impl Into<String>, color: u32) -> Div {
    div()
        .text_size(px(12.))
        .text_color(rgb(color))
        .child(s.into())
}

fn clock(time: f64) -> String {
    let ms = (time.max(0.) * 1000.).round() as u64;
    format!("{:02}:{:02}.{:03}", ms / 60000, ms / 1000 % 60, ms % 1000)
}

impl AppState {
    fn version_button(
        &self,
        id: impl Into<String>,
        name: impl Into<String>,
        variant: ButtonVariant,
        enabled: bool,
        action: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        cx: &Context<Self>,
    ) -> AnyElement {
        Button::new(
            ElementId::Name(format!("versions:{}", id.into()).into()),
            name,
        )
        .variant(variant)
        .disabled(!enabled)
        .on_click(cx.listener(move |s, _, _, cx| {
            cx.stop_propagation();
            action(s, cx);
            cx.notify();
        }))
        .into_animated_element(self.palette(), self.metrics(), self.reduced)
        .h(px(29.))
        .flex_none()
        .px(px(10.))
        .py_0()
        .text_size(px(12.))
        .into_any_element()
    }

    fn version_picker(&mut self, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette();
        let count = self.library_mgr.duplicates.len();
        let group = self
            .versions
            .group
            .and_then(|g| self.library_mgr.duplicates.get(g).map(|_| g));
        let all = group.is_none();
        let mut top = row()
            .child(self.version_button(
                "auto",
                crate::ui_format!("查重候选 · {count} 组", "Potential duplicates · {count} groups"),
                if all { Ghost } else { Tinted },
                count > 0,
                |s, cx| s.open_version_group(0, cx),
                cx,
            ))
            .child(self.version_button(
                "manual",
                crate::i18n::text("从曲库自选", "Choose from library"),
                if all { Tinted } else { Ghost },
                true,
                |s, _| {
                    s.versions.group = None;
                    s.versions.scroll = gpui::UniformListScrollHandle::new();
                },
                cx,
            ));
        let rows = if let Some(g) = group {
            top = top
                .child(self.version_button(
                    "prev",
                    crate::i18n::text("上一组", "Previous"),
                    Ghost,
                    g > 0,
                    move |s, cx| s.open_version_group(g.saturating_sub(1), cx),
                    cx,
                ))
                .child(label(format!("{} / {count}", g + 1), p.text_muted))
                .child(self.version_button(
                    "next",
                    crate::i18n::text("下一组", "Next"),
                    Ghost,
                    g + 1 < count,
                    move |s, cx| s.open_version_group(g + 1, cx),
                    cx,
                ));
            self.library_mgr.duplicates[g].items.len()
        } else {
            if self.versions.search.is_none() {
                let weak = cx.entity().downgrade();
                self.versions.search = Some(cx.new(|cx| {
                    let mut input =
                        SearchInput::new("versions:query".into(), crate::i18n::text("搜索歌名、歌手、专辑", "Search tracks, artists or albums"), p, cx);
                    input.set_on_change(move |text, _, cx| {
                        let _ = weak.update(cx, |s, cx| {
                            let query = text.trim().to_lowercase();
                            s.versions.scroll = gpui::UniformListScrollHandle::new();
                            s.versions.filter_task = None;
                            s.versions.filtered = None;
                            if !query.is_empty() {
                                s.versions.filtered = Some(Vec::new());
                                let entries = s.search_index.clone();
                                let result = cx.background_executor().spawn(async move {
                                    entries.query(&query, &AtomicBool::new(false)).0
                                });
                                s.versions.filter_task = Some(cx.spawn(async move |s, cx| {
                                    let matches = result.await;
                                    let _ = s.update(cx, |s, cx| {
                                        s.versions.filtered = Some(matches);
                                        cx.notify();
                                    });
                                }));
                            }
                            cx.notify();
                        });
                    });
                    input
                }));
            }
            if let Some(search) = &self.versions.search {
                search.update(cx, |input, cx| {
                    input.set_placeholder(crate::i18n::text("搜索歌名、歌手、专辑", "Search tracks, artists or albums"), cx);
                    input.set_palette(p, cx);
                    input.set_surface(SurfaceMaterial::DewFrost, self.reduced, cx);
                    input.set_width((width - 310.).clamp(190., 340.), cx);
                });
                top = top.child(search.clone());
            }
            self.versions
                .filtered
                .as_ref()
                .map_or(self.tracks.len(), Vec::len)
        };
        let root = div()
            .w_full()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(5.))
            .child(top);
        if rows == 0 {
            let message = if self.tracks.is_empty() {
                crate::i18n::text("在设置中添加本地曲库后，可以选择两个录音版本。", "Add a music folder in Settings to compare two recordings.")
            } else {
                crate::i18n::text("没有匹配的曲目，试试搜索歌手或专辑。", "No matches. Try an artist or album.")
            };
            return root.child(label(message, p.text_muted)).into_any_element();
        }
        let list = uniform_list(
            "versions:tracks",
            rows,
            cx.processor(move |s, visible: Range<usize>, _, cx| {
                visible
                    .filter_map(|r| {
                        let i = if let Some(g) = group {
                            s.library_mgr.duplicates.get(g)?.items.get(r)?.track_index
                        } else if let Some(hits) = &s.versions.filtered {
                            *hits.get(r)?
                        } else {
                            r
                        };
                        let t = s.tracks.get(i)?;
                        let k = Key::of(t);
                        let mut line = div()
                            .flex()
                            .flex_none()
                            .w_full()
                            .items_center()
                            .gap(px(5.))
                            .h(px(42.))
                            .px(px(5.))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        label(
                                            format!("{}  ·  {}  ·  {}", t.title, t.artist, t.album),
                                            p.text,
                                        )
                                        .truncate(),
                                    )
                                    .child(
                                        label(
                                            format!(
                                                "{}  ·  {} Hz  ·  {}",
                                                t.spec.codec,
                                                t.spec.sample_rate,
                                                t.path
                                                    .file_name()
                                                    .unwrap_or_default()
                                                    .to_string_lossy()
                                            ),
                                            p.text_muted,
                                        )
                                        .text_size(px(10.5))
                                        .truncate(),
                                    ),
                            );
                        for (side, name) in ["A", "B"].into_iter().enumerate() {
                            let selected = s.versions.chosen[side].as_ref() == Some(&k);
                            line = line.child(s.version_button(
                                format!("select:{side}:{i}"),
                                if selected {
                                    crate::ui_format!("已选 {name}", "{name} selected")
                                } else {
                                    crate::ui_format!("选作 {name}", "Use as {name}")
                                },
                                if selected { Tinted } else { Ghost },
                                true,
                                move |s, cx| s.choose_side(side, i, cx),
                                cx,
                            ));
                        }
                        Some(line.into_any_element())
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.versions.scroll)
        .with_sizing_behavior(ListSizingBehavior::Auto)
        .h(px(42. * rows.min(3) as f32))
        .w_full()
        .flex_none();
        root.child(
            div()
                .w_full()
                .flex_none()
                .rounded(px(12.))
                .overflow_hidden()
                .bg(rgba((p.surface << 8) | 0xc8))
                .child(list),
        )
        .into_any_element()
    }

    fn edition_card(&self, side: usize, cx: &Context<Self>) -> AnyElement {
        let p = self.palette();
        let name = ["A", "B"][side];
        let key = self.versions.chosen[side].as_ref();
        let active = self.active_side() == Some(side);
        let preferred = key.is_some_and(|k| self.versions.book.suggested(k) == Some(k));
        let t = key
            .and_then(|k| k.index(self))
            .and_then(|i| self.tracks.get(i));
        let mut card = div()
            .min_w_0()
            .when(self.vw >= 508., |d| d.flex_1())
            .when(self.vw < 508., |d| d.flex_none().w_full())
            .flex()
            .flex_col()
            .gap(px(4.))
            .p(px(12.))
            .rounded(px(16.))
            .border_1()
            .border_color(rgb(if active { p.accent } else { p.border }))
            .bg(if active {
                rgba((p.accent << 8) | 0x16)
            } else {
                rgb(p.surface)
            });
        let title = t.map_or_else(
            || {
                if key.is_some() {
                    crate::i18n::text("文件暂时不可用", "File unavailable").into()
                } else {
                    crate::ui_format!("请选择版本 {name}", "Choose version {name}")
                }
            },
            |t| t.title.clone(),
        );
        card = card.child(
            label(format!("{name}    {title}"), p.text)
                .text_size(px(15.))
                .font_weight(FontWeight::SEMIBOLD)
                .truncate(),
        );
        if let Some(t) = t {
            let filename = t.path.file_name().unwrap_or_default().to_string_lossy();
            let cue = t
                .cue_start
                .map_or_else(String::new, |v| format!(" · CUE {}", clock(v)));
            card = card
                .child(label(format!("{}  ·  {}", t.artist, t.album), p.text_muted).truncate())
                .child(
                    label(
                        format!(
                            "{}  ·  {} bit / {:.1} kHz{cue}",
                            t.spec.codec,
                            t.spec.bit_depth,
                            t.spec.sample_rate as f32 / 1000.
                        ),
                        p.text_muted,
                    )
                    .truncate(),
                )
                .child(label(filename, p.text_muted).text_size(px(11.)).truncate());
        }
        if let Some(w) = self.version_window() {
            let start = w.begins[side];
            card = card.child(
                label(
                    format!("{}  –  {}", clock(start), clock(start + w.duration)),
                    p.text,
                )
                .truncate(),
            );
        }
        if let Some(levels) = self.versions.levels {
            card = card.child(
                label(
                    crate::ui_format!(
                        "{:.1} LUFS  ·  数字增益 {:+.1} dB", "{:.1} LUFS  ·  Gain {:+.1} dB",
                        levels.lufs[side], levels.db[side]
                    ),
                    p.accent,
                )
                .truncate(),
            );
        }
        let same = self
            .versions
            .pair()
            .is_some_and(|keys| self.versions.book.relation(&keys) == Relation::Same);
        let play = self.version_button(
            format!("play:{name}"),
            if active {
                crate::ui_format!("重听 {name}", "Replay {name}")
            } else {
                crate::ui_format!("试听 {name}", "Play {name}")
            },
            if active { Primary } else { Tinted },
            self.version_window().is_some() && self.versions.measuring.is_none(),
            move |s, cx| s.audition_side(side, cx),
            cx,
        );
        let full = self.version_button(
            format!("full:{name}"),
            crate::i18n::text("播放全曲", "Play full track"),
            Ghost,
            t.is_some(),
            move |s, cx| {
                let Some(i) = s.versions.chosen[side].as_ref().and_then(|k| k.index(s)) else {
                    return;
                };
                if !s.tracks[i].path.is_file() {
                    s.versions.error = Some(crate::i18n::text("找不到文件，请先修复路径", "Repair the missing file path first."));
                    return;
                }
                s.close_versions(cx);
                s.play_exact_version(i, cx);
            },
            cx,
        );
        card.child(row().child(play).child(full).when(same, |r| {
            r.child(self.version_button(
                format!("prefer:{name}"),
                if preferred {
                    crate::i18n::text("默认版本 ✓", "Default ✓")
                } else {
                    crate::i18n::text("设为默认", "Set default")
                },
                if preferred { Tinted } else { Ghost },
                t.is_some() && !self.versions.read_error,
                move |s, _| {
                    if let Some(key) = s.versions.chosen[side].as_ref() {
                        s.versions.book.prefer(key);
                        s.versions.save();
                        s.studio.favorites_changed();
                    }
                },
                cx,
            ))
        }))
        .into_any_element()
    }

    fn edition_options(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let focus = self.focus.get("versions:position", cx);
        let p = self.palette();
        let v = &self.versions;
        let Some(keys) = v.pair() else {
            return label(
                crate::i18n::text("从列表分别选择 A、B，可跨专辑试听。原文件与标签保持不变。", "Select A and B from any albums. Files and tags stay unchanged."),
                p.text_muted,
            )
            .into_any_element();
        };
        let relation = v.book.relation(&keys);
        let editable = !v.read_error && self.version_indices().is_some();
        let mut identity = row().child(label(crate::i18n::text("录音关系", "Recording"), p.text_muted));
        for (id, name, rel) in [
            ("linked", crate::i18n::text("同一录音", "Same take"), Relation::Same),
            ("live", crate::i18n::text("不同演出", "Different take"), Relation::Different),
            ("none", crate::i18n::text("未确认", "Unconfirmed"), Relation::Unknown),
        ] {
            identity = identity.child(self.version_button(
                id,
                name,
                if relation == rel { Tinted } else { Ghost },
                editable,
                move |s, _| {
                    if let Some(keys) = s.versions.pair() {
                        s.versions.book.classify(&keys, rel);
                        s.versions.save();
                        s.studio.favorites_changed();
                    }
                },
                cx,
            ));
        }
        let note = match relation {
            Relation::Same => crate::i18n::text("默认版用于点播，切换关系会将 B 移出此组", "The default plays on request. Changing the link removes B from this group."),
            Relation::Different => crate::i18n::text("保留演出各自的播放选择", "Keep each performance’s playback choice."),
            Relation::Unknown => crate::i18n::text("确认同一录音后可设默认版本", "Confirm the same take to set a default."),
        };
        identity = identity.child(label(note, p.text_muted).text_size(px(11.)));
        let mut range = row()
            .child(label(crate::i18n::text("起点", "Start"), p.text_muted))
            .child(self.version_button(
                "back",
                crate::i18n::text("−5 秒", "−5 s"),
                Ghost,
                true,
                |s, cx| s.adjust_comparison(Adjustment::Move(-5.), cx),
                cx,
            ))
            .child(self.version_button(
                "forward",
                crate::i18n::text("+5 秒", "+5 s"),
                Ghost,
                true,
                |s, cx| s.adjust_comparison(Adjustment::Move(5.), cx),
                cx,
            ))
            .child(
                self.version_button(
                    "playhead",
                    crate::i18n::text("用播放位置", "Use playhead"),
                    Ghost,
                    self.version_indices()
                        .is_some_and(|ids| self.selected.is_some_and(|i| ids.contains(&i)))
                        && self.snapshot_matches_track(&self.snap),
                    |s, cx| s.adjust_comparison(Adjustment::Here, cx),
                    cx,
                ),
            )
            .child(label(crate::i18n::text("  选段", "Range"), p.text_muted));
        for (i, len) in LENGTHS.iter().enumerate() {
            range = range.child(self.version_button(
                format!("length:{i}"),
                crate::ui_format!("{len} 秒", "{len} s"),
                if v.length == i { Tinted } else { Ghost },
                true,
                move |s, cx| s.adjust_comparison(Adjustment::Length(i), cx),
                cx,
            ));
        }
        let timeline = self.version_window().and_then(|w| {
            let ids = self.version_indices()?;
            let [a, b] = ids.map(|i| self.tracks[i].duration);
            let offset = w.begins[1] - w.begins[0];
            let low = (-offset).max(0.);
            let high = a.min(b - offset) - w.duration;
            if high - low < 0.05 {
                return None;
            }
            Some(
                forma_ui::TactileSlider::new(
                    "versions:position".into(),
                    w.begins[0] as f32,
                    low as f32,
                    high as f32,
                    &focus,
                    v.dragging.clone(),
                    |s: &mut Self, position, _, cx| {
                        s.adjust_comparison(Adjustment::Scrub(f64::from(position)), cx)
                    },
                )
                .label(crate::i18n::text("试听起点", "Preview start"))
                .fill(true)
                .volume_fader()
                .step(0.01)
                .reduced_motion(self.reduced)
                .trailing_value(clock(w.begins[0]))
                .into_element(p, self.metrics(), cx)
                .flex_none(),
            )
        });
        let mut offsets = row().child(
            label(
                crate::ui_format!("B 起点  {:+} ms", "B start  {:+} ms", v.book.offset(&keys)),
                p.text_muted,
            )
            .min_w(px(106.)),
        );
        for (ms, text) in [
            (-1000, crate::i18n::text("−1 秒", "−1 s")),
            (-100, "−100"),
            (-10, "−10"),
            (0, crate::i18n::text("归零", "Reset")),
            (10, "+10"),
            (100, "+100"),
            (1000, crate::i18n::text("+1 秒", "+1 s")),
        ] {
            offsets = offsets.child(self.version_button(
                format!("offset:{ms}"),
                text,
                Ghost,
                editable,
                move |s, cx| s.adjust_comparison(Adjustment::Offset((ms != 0).then_some(ms)), cx),
                cx,
            ));
        }
        let matching = v.measuring.is_some() || v.levels.is_some();
        let match_button = self.version_button(
            "level",
            if v.measuring.is_some() {
                crate::i18n::text("取消测量", "Cancel")
            } else if matching {
                crate::i18n::text("关闭响度匹配", "Stop matching")
            } else {
                crate::i18n::text("匹配选段响度", "Match loudness")
            },
            if matching { Tinted } else { Ghost },
            matching || self.version_window().is_some(),
            move |s, cx| {
                if matching {
                    s.reset_comparison(cx)
                } else {
                    s.measure_versions(cx)
                }
            },
            cx,
        );
        let caption = if self.version_window().is_none() {
            crate::i18n::text("选段没有重合，请调整偏移或检查曲目时长", "No overlap. Adjust the offset or check track lengths.")
        } else if v.measuring.is_some() {
            crate::i18n::text("正在读取两个选段，不写入原文件", "Reading both clips. Files stay unchanged.")
        } else if matching {
            crate::i18n::text("仅衰减较响的选段，试听期间替代响度均衡", "The louder clip is attenuated in place of playback normalization.")
        } else {
            crate::i18n::text("切换时从同一选段开头循环，关闭后暂停", "Switching loops from the same start. Closing pauses playback.")
        };
        div()
            .w_full()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(identity)
            .child(range)
            .children(timeline)
            .child(offsets)
            .child(
                row()
                    .child(match_button)
                    .child(label(caption, p.text_muted)),
            )
            .into_any_element()
    }

    pub(crate) fn render_versions(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette();
        let metrics = self.metrics();
        let width = (self.vw - 32.).clamp(286., 728.);
        let picker = self.version_picker(width, cx);
        let mut body = div()
            .id("versions:scroll")
            .w_full()
            .max_h(px(
                (self.vh - 132.).clamp(140., 620.)
            ))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(picker);
        if !self.tracks.is_empty() {
            body = body
                .child(
                    div()
                        .w_full()
                        .flex_none()
                        .flex()
                        .gap(px(9.))
                        .when(width < 476., |d| d.flex_col())
                        .child(self.edition_card(0, cx))
                        .child(self.edition_card(1, cx)),
                )
                .child(self.edition_options(cx));
        }
        if let Some(side) = self.active_side()
            && self.snapshot_matches_track(&self.snap)
            && self.snap.output_open
            && self.snap.section_pass.is_some()
            && let Some(db) = self.snap.comparison_gain_db
        {
            body = body.child(
                label(
                    crate::ui_format!(
                        "信号链路   {}  ·  PCM  →  数字增益 {db:+.1} dB  →  WASAPI {:.1} kHz", "Signal   {}  ·  PCM  →  Gain {db:+.1} dB  →  WASAPI {:.1} kHz",
                        ["A", "B"][side],
                        self.snap.output_rate as f32 / 1000.
                    ),
                    p.accent,
                )
                .flex_none(),
            );
        }
        let status = if self.versions.read_error {
            Some(crate::i18n::text("版本记录读取失败，已暂停写入", "Can’t read version data. Saving is disabled."))
        } else if self.versions.write_error {
            Some(crate::i18n::text("版本记录写入失败，本次选择仅在当前窗口生效", "Can’t save version data. Changes apply to this window only."))
        } else {
            self.versions.error
        };
        if let Some(msg) = status {
            body = body.child(label(msg, p.error).flex_none());
        }
        let focus = self.focus.get("hub.versions.dialog", cx);
        let mut dialog = Dialog::<Self>::new("hub:versions".into(), crate::i18n::text("多版本试听", "Compare versions"), &focus)
            .reduced_motion(self.reduced)
            .width(width)
            .content(body);
        if self.vh < 605. && self.vw > 490. {
            dialog = dialog.action(
                label(crate::i18n::text("滚动查看对齐与响度设置", "Scroll for timing and loudness"), p.text_muted)
                    .text_size(px(11.))
                    .flex_1(),
            );
        }
        if self.active_side().is_some() {
            dialog = dialog.action(self.version_button(
                "pause",
                crate::i18n::text("结束试听", "Stop"),
                Tinted,
                true,
                |s, cx| s.pause_comparison(cx),
                cx,
            ));
        }
        dialog
            .action(self.version_button(
                "close",
                crate::i18n::text("完成", "Done"),
                Primary,
                true,
                |s, cx| s.close_versions(cx),
                cx,
            ))
            .backed_glass(
                GlassSheet::new("hub.versions.glass".into(), GlassTier::Popover)
                    .material(SurfaceMaterial::DewFrost)
                    .backdrop(self.surface_backdrop(false)),
            )
            .on_close(|s, _, cx| s.close_versions(cx))
            .into_element(p, metrics, cx)
            .into_any_element()
    }
}

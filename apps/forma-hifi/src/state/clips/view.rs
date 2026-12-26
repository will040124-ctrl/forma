use forma_ui::ControlFeedback as _;
use super::*;
use forma_ui::{Button, ButtonVariant, ButtonVariant::*, Icon, IconKind, ReliefKind, ReliefMotion};
use gpui::{
    AnyElement, ClickEvent, Div, ElementId, FontWeight, ListSizingBehavior, px, rgb, rgba,
    uniform_list,
};
use std::ops::Range;

fn row(height: f32) -> Div {
    div()
        .w_full()
        .h(px(height))
        .flex_none()
        .flex()
        .items_center()
        .gap(px(5.))
}
fn label(title: impl Into<String>, color: u32) -> Div {
    div()
        .min_w_0()
        .flex_1()
        .truncate()
        .text_size(px(12.))
        .text_color(rgb(color))
        .child(title.into())
}

impl AppState {
    fn clip_button(
        &self,
        id: &'static str,
        name: impl Into<String>,
        variant: ButtonVariant,
        action: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        cx: &Context<Self>,
    ) -> AnyElement {
        let step_label = match id {
            "clip:a-" => Some(crate::i18n::text("起点提前 0.1 秒", "Move start 0.1 seconds earlier")),
            "clip:a+" => Some(crate::i18n::text("起点延后 0.1 秒", "Move start 0.1 seconds later")),
            "clip:b-" => Some(crate::i18n::text("终点提前 0.1 秒", "Move end 0.1 seconds earlier")),
            "clip:b+" => Some(crate::i18n::text("终点延后 0.1 秒", "Move end 0.1 seconds later")),
            _ => None,
        };
        Button::new(id.into(), name)
            .variant(variant)
            .on_click(cx.listener(move |s, _, _, cx| {
                cx.stop_propagation();
                action(s, cx);
                cx.notify();
            }))
            .into_animated_element(self.palette(), self.metrics(), self.reduced)
            .when_some(step_label, |b, label| b.aria_label(label))
            .flex_none()
            .text_size(px(12.))
            .h(px(29.))
            .px(px(9.))
            .py_0()
            .into_any_element()
    }

    pub(crate) fn render_clips(
        &mut self,
        w: f32,
        h: f32,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = self.palette();
        let shelf = self.clips.library;
        let count = self.clips.db.items.len();
        let tight = h < 322.;
        let gap = if tight { 6. } else { 10. };
        let active = self.clips.draft.as_ref().is_some_and(|d| {
            self.current_track().is_some_and(|t| d.source.identifies(t))
                && self.now_online.is_none()
                && self.pending_online.is_none()
        });
        let editing = self
            .clips
            .draft
            .as_ref()
            .is_some_and(|d| d.editing.is_some());
        let changed = !shelf && !active;
        let title = if editing {
            crate::i18n::text("编辑片段", "Edit clip")
        } else {
            crate::i18n::text("从当前歌曲选取", "Clip current track")
        };
        let status = if self.clips.db.read_failed {
            crate::i18n::text("收藏文件读取失败，已禁止写入", "Couldn’t read the collection. Saving is disabled.").to_owned()
        } else if let Some(msg) = &self.clips.status {
            msg.clone()
        } else if changed {
            let title = self
                .clips
                .draft
                .as_ref()
                .map_or("", |d| d.source.title.as_str());
            crate::ui_format!("{title} · 试听后可选歌词", "{title} · Play to select lyrics")
        } else if shelf {
            if count > 0 && w > 620. {
                crate::i18n::text("按 Ctrl+K 搜索名称、歌曲或备注", "Ctrl+K to search by name, song or note").into()
            } else {
                String::new()
            }
        } else if self
            .clips
            .draft
            .as_ref()
            .is_some_and(|d| d.first_line.is_some())
        {
            crate::i18n::text("再选一句作为终点", "Choose the last line").into()
        } else if w > 550.
            && self
                .clips
                .draft
                .as_ref()
                .is_some_and(|d| !d.markers.is_empty())
        {
            crate::i18n::text("点波形下方的色条，找回已收藏片段", "Select a colored bar below the waveform to reopen a clip.").into()
        } else if w > 550.
            && self
                .lyric
                .as_ref()
                .is_some_and(|l| !l.lyrics.lines.is_empty())
        {
            crate::i18n::text("拖动波形选段，或依次点选首尾两句歌词", "Drag across the waveform or select the first and last lyric lines.").into()
        } else if w > 550. {
            crate::i18n::text("拖动波形选取片段，点按两侧按钮微调", "Drag to select. Use the side buttons to fine-tune.").into()
        } else {
            crate::i18n::text("拖动波形选段", "Drag to select").into()
        };
        let toolbar = row(31.)
            .child(self.clip_button(
                "clips:edit",
                title,
                if shelf { Ghost } else { Tinted },
                move |s, cx| {
                    s.clips.pending = None;
                    s.clips.status = None;
                    if active || editing {
                        s.clips.library = false;
                    } else {
                        s.new_clip_draft(None, cx);
                    }
                },
                cx,
            ))
            .child(self.clip_button(
                "clips:shelf",
                crate::ui_format!("已收藏 {count}", "Saved · {count}"),
                if shelf { Tinted } else { Ghost },
                |s, _| {
                    s.clips.library = true;
                    s.clips.pending = None;
                    s.clips.status = None;
                },
                cx,
            ))
            .child(label(
                status,
                if self.clips.db.read_failed || self.clips.status.is_some() {
                    p.error
                } else {
                    p.text_muted
                },
            ))
            .when(!shelf && (editing || changed), |d| {
                d.child(self.clip_button(
                    "clips:new",
                    crate::i18n::text("新建", "New"),
                    Ghost,
                    |s, cx| s.new_clip_draft(None, cx),
                    cx,
                ))
            })
            .when(self.listening.b.is_some(), |d| {
                d.child(self.clip_button(
                    "clips:stop-loop",
                    crate::i18n::text("退出循环", "End loop"),
                    Tinted,
                    |s, cx| s.exit_section(cx),
                    cx,
                ))
            });
        let root = div()
            .flex()
            .flex_col()
            .w(px(w))
            .h(px(h))
            .gap(px(gap))
            .overflow_hidden()
            .text_color(rgb(p.text))
            .child(toolbar);
        let body_h = (h - 31. - gap).max(1.);
        let content = if shelf {
            self.clip_shelf(w, body_h, cx)
        } else if let Some(d) = self.clips.draft.as_ref() {
            self.clip_editor(d, w, body_h, active, cx)
        } else {
            self.no_clips(cx)
        };
        root.child(content).into_any_element()
    }

    fn clip_edge_controls(&self, right: bool, t: f64, cx: &Context<Self>) -> AnyElement {
        let p = self.palette();
        let (minus, plus, tag) = if right {
            ("clip:b-", "clip:b+", "B")
        } else {
            ("clip:a-", "clip:a+", "A")
        };
        let adjust = move |delta: f64| {
            move |s: &mut AppState, _: &mut Context<AppState>| {
                if let Some(d) = &mut s.clips.draft {
                    let old = if right { d.b } else { d.a };
                    d.move_edge(right, old + delta);
                }
            }
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .rounded_full()
            .bg(rgba(p.elevation().well_bg))
            .child(self.clip_button(minus, "−", Ghost, adjust(-0.1), cx))
            .child(
                div()
                    .font_family("Consolas")
                    .text_size(px(12.5))
                    .text_color(rgb(p.accent))
                    .child(format!("{tag} {}", stamp(t))),
            )
            .child(self.clip_button(plus, "＋", Ghost, adjust(0.1), cx))
            .into_any_element()
    }

    fn clip_editor(
        &self,
        d: &Draft,
        w: f32,
        h: f32,
        active: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = self.palette();
        let gap = if h < 280. { 6. } else { 10. };
        let compact = h < 280.;
        let available = (h - 30. - 34. - 31. - 3. * gap).max(1.);
        let lyrics = self
            .lyric
            .as_ref()
            .filter(|l| active && !l.lyrics.lines.is_empty())
            .map(|l| l.lyrics.clone());
        let both = available >= 165. && lyrics.is_some();
        let show_text = lyrics.is_some() && (both || d.show_text);
        let wave_h = if both {
            (available * 0.34).clamp(58., 112.)
        } else {
            available
        };
        let times = row(30.)
            .child(self.clip_edge_controls(false, d.a, cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_center()
                    .truncate()
                    .text_size(px(12.))
                    .text_color(rgb(p.text_muted))
                    .child(if w > 620. {
                        crate::ui_format!("选取 {:.2} 秒   ·   每步 0.1 秒", "{:.2} s selected   ·   0.1 s steps", d.b - d.a)
                    } else {
                        crate::ui_format!("{:.1} 秒", "{:.1} s", d.b - d.a)
                    }),
            )
            .child(self.clip_edge_controls(true, d.b, cx));
        let name_w = (w * 0.43).floor();
        let material = self.surfaces.get(crate::surface_preferences::SurfaceTarget::Search);
        for (field, width) in [(&d.name, name_w), (&d.note, w - name_w - 6.)] {
            field.update(cx, |f, cx| {
                f.set_width(width, cx);
                f.set_palette(p, cx);
                f.set_surface(material, self.reduced, cx);
            });
        }
        let fields = row(34.).child(d.name.clone()).child(d.note.clone());
        let scene_title = if let Some(scene) = &d.scene {
            format!("✓ {}", scene.scene().0.name_zh())
        } else if w < 545. {
            crate::i18n::text("附演出", "Scene").into()
        } else {
            crate::i18n::text("附上当前演出", "Include current scene").into()
        };
        let actions = row(31.)
            .when(!both && lyrics.is_some(), |bar| {
                bar.child(self.clip_button(
                    "clip:show-text",
                    if show_text {
                        crate::i18n::text("波形选段", "Waveform")
                    } else {
                        crate::i18n::text("歌词选段", "Lyrics")
                    },
                    Tinted,
                    |s, _| {
                        if let Some(d) = &mut s.clips.draft {
                            d.show_text = !d.show_text;
                        }
                    },
                    cx,
                ))
            })
            .when(active, |bar| {
                bar.child(self.clip_button(
                    "clip:scene",
                    scene_title,
                    if d.scene.is_some() { Tinted } else { Ghost },
                    |s, _| {
                        let scene = s.live_scene();
                        if let Some(d) = &mut s.clips.draft {
                            d.scene = if d.scene.is_some() { None } else { Some(scene) };
                        }
                    },
                    cx,
                ))
            })
            .child(div().flex_1())
            .child(self.clip_button(
                "clip:listen",
                crate::i18n::text("试听", "Listen"),
                Secondary,
                |s, cx| {
                    if let Some(d) = &s.clips.draft {
                        s.play_passage(d.snapshot(cx), Listen::Start, cx);
                    }
                },
                cx,
            ))
            .when(self.listening.b.is_none(), |bar| {
                bar.child(self.clip_button(
                    "clip:loop",
                    if w > 510. { crate::i18n::text("循环试听", "Loop clip") } else { crate::i18n::text("循环", "Loop") },
                    Secondary,
                    |s, cx| {
                        if let Some(d) = &s.clips.draft {
                            s.play_passage(d.snapshot(cx), Listen::Loop, cx);
                        }
                    },
                    cx,
                ))
            })
            .child(self.clip_button(
                "clip:save",
                if d.editing.is_some() {
                    crate::i18n::text("保存更改", "Save changes")
                } else {
                    crate::i18n::text("收藏这段", "Save clip")
                },
                Primary,
                |s, cx| s.save_clip(cx),
                cx,
            ));
        let mut body = div()
            .w_full()
            .h(px(h))
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(gap));
        if !show_text || both {
            body = body.child(self.clip_wave(d, wave_h, cx));
        }
        body = body.child(times);
        if show_text && let Some(lyrics) = lyrics {
            let height = if both {
                available - wave_h - gap
            } else {
                available
            };
            let offset = -self.lyric_time_for_position(0.);
            let list = uniform_list(
                "clips:lyrics",
                lyrics.lines.len(),
                cx.processor(move |s, range: Range<usize>, _, cx| {
                    let Some(draft) = s.clips.draft.as_ref() else {
                        return vec![];
                    };
                    range
                        .filter_map(|i| {
                            let line = lyrics.lines.get(i)?;
                            let time = line.start + offset;
                            let selected =
                                line.end + offset > draft.a + 0.001 && time < draft.b - 0.001;
                            let anchor = draft.first_line == Some(i);
                            let marker = draft
                                .markers
                                .iter()
                                .find(|(_, a, b)| *a < line.end + offset && *b > time)
                                .map(|m| m.0);
                            let label = if line.text.trim().is_empty() {
                                crate::i18n::text("间奏", "Interlude").to_string()
                            } else {
                                line.text.clone()
                            };
                            let src = lyrics.clone();
                            Some(
                                div()
                                    .id(ElementId::named_usize("clip:line", i))
                                    .role(gpui::Role::Button)
                                    .aria_label(label.clone())
                                    .tab_index(0)
                                    .cursor_pointer()
                                    .w_full()
                                    .h(px(if compact { 29. } else { 36. }))
                                    .flex()
                                    .items_center()
                                    .px(px(10.))
                                    .gap(px(12.))
                                    .rounded(px(8.))
                                    .aria_selected(selected)
                                    .when(anchor, |r| r.bg(rgba((p.accent << 8) | 18)))
                                    .focus_visible(move |r| r.bg(rgb(p.focus_ring).opacity(0.15)))
                                    .feedback_radius(p.accent, selected, s.reduced, 8.)
                                    .child(
                                        div()
                                            .font_family("Consolas")
                                            .text_size(px(11.))
                                            .text_color(rgb(p.text_muted))
                                            .child(stamp(time)),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .truncate()
                                            .text_size(px(14.))
                                            .text_color(rgb(if selected {
                                                p.accent
                                            } else {
                                                p.text
                                            }))
                                            .when(selected, |d| d.font_weight(FontWeight::SEMIBOLD))
                                            .child(label),
                                    )
                                    .when_some(marker.filter(|_| !anchor), |r, index| {
                                        let motion = ReliefMotion::default();
                                        let saved = motion.lettering(crate::i18n::text("已收藏", "Saved"), p.accent, p);
                                        r.child(
                                            div()
                                                .id(ElementId::named_usize("clip:marked-line", i))
                                                .relative()
                                                .cursor_pointer()
                                                .role(gpui::Role::Button)
                                                .aria_label(crate::i18n::text("查看已收藏片段", "View saved clips"))
                                                .text_size(px(11.))
                                                .text_color(rgb(p.accent))
                                                .px(px(9.))
                                                .py(px(3.))
                                                .tab_index(0)
                                                .rounded(px(7.))
                                                .block_mouse_except_scroll()
                                                .focus_visible(move |r| r.bg(rgb(p.focus_ring).opacity(0.16)))
                                                .relief_feedback(p, false, s.reduced, ReliefKind::Inscription, motion.clone())
                                                .child(motion.wrap(saved))
                                                .on_click(cx.listener(
                                                    move |s, _: &ClickEvent, _, cx| {
                                                        cx.stop_propagation();
                                                        s.clips.reveal_marker(index);
                                                        cx.notify();
                                                    },
                                                )),
                                        )
                                    })
                                    .when(anchor, |r| {
                                        r.child(
                                            div()
                                                .text_size(px(11.))
                                                .text_color(rgb(p.accent))
                                                .child(crate::i18n::text("再选末句", "Pick last line")),
                                        )
                                    })
                                    .on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                                        cx.stop_propagation();
                                        if let Some(d) = s.clips.draft.as_mut() {
                                            d.pick_line(&src, i, offset);
                                        }
                                        cx.notify();
                                    }))
                                    .into_any_element(),
                            )
                        })
                        .collect::<Vec<_>>()
                }),
            )
            .track_scroll(&d.scroll)
            .with_sizing_behavior(ListSizingBehavior::Auto)
            .w_full()
            .h(px(height))
            .flex_none();
            body = body.child(list);
        }
        body.child(fields).child(actions).into_any_element()
    }
    fn no_clips(&self, cx: &Context<Self>) -> AnyElement {
        let p = self.palette();
        div()
            .flex_1()
            .w_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(9.))
            .child(Icon::builtin(IconKind::WaveScan, 36., p.accent).into_element())
            .child(
                div()
                    .text_size(px(16.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(crate::i18n::text("留下喜欢的那几秒", "Save your favorite moments")),
            )
            .child(
                div()
                    .text_size(px(12.5))
                    .text_color(rgb(p.text_muted))
                    .child(crate::i18n::text("播放本地歌曲后，拖动波形或点两句歌词即可收藏", "Play a local track, then drag on the waveform or select two lyric lines.")),
            )
            .when(self.current_track().is_some(), |d| {
                d.child(self.clip_button(
                    "clips:empty",
                    crate::i18n::text("选取片段", "Select clip"),
                    Primary,
                    |s, cx| s.new_clip_draft(None, cx),
                    cx,
                ))
            })
            .into_any_element()
    }

    fn clip_details(&self, item: &Clip, height: f32) -> AnyElement {
        let p = self.palette();
        let live = self
            .current_track()
            .is_some_and(|t| item.source.identifies(t));
        let quote = self
            .lyric
            .as_ref()
            .filter(|_| live)
            .map(|l| {
                let lyrics = &l.lyrics.lines;
                let a = self.lyric_time_for_position(item.a);
                let b = self.lyric_time_for_position(item.b);
                lyrics
                    .iter()
                    .filter(|line| line.start < b && line.end > a && !line.text.trim().is_empty())
                    .take(3)
                    .map(|line| line.text.trim())
                    .collect::<Vec<_>>()
                    .join("    ")
            })
            .unwrap_or_default();
        let time = self
            .stage_position()
            .filter(|_| live)
            .map(|t| t / item.source.duration);
        let begin = item.a / item.source.duration;
        let end = item.b / item.source.duration;
        let envelope = item.envelope.clone();
        let detail = if quote.is_empty() {
            item.note.clone()
        } else {
            quote
        };
        let caption = height >= 170. && !detail.is_empty();
        div()
            .flex_none()
            .w_full()
            .h(px(height))
            .flex()
            .flex_col()
            .gap(px(8.))
            .p(px(13.))
            .rounded(px(16.))
            .bg(rgba(p.elevation().well_bg))
            .child(
                row(25.)
                    .child(
                        label(
                            format!("{}    ·    {}", item.source.title, item.source.artist),
                            p.text,
                        )
                        .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(rgb(p.accent))
                            .child(format!("A  {}    —    B  {}", stamp(item.a), stamp(item.b))),
                    ),
            )
            .child(
                gpui::canvas(
                    |_, _, _| (),
                    move |b, _, win, _| {
                        let w = f32::from(b.size.width);
                        let h = f32::from(b.size.height);
                        let rect = |x: f32, y: f32, l: f32, t: f32| {
                            gpui::Bounds::new(
                                gpui::point(b.origin.x + px(x), b.origin.y + px(y)),
                                gpui::size(px(l), px(t)),
                            )
                        };
                        let a = w * begin as f32;
                        let z = w * end as f32;
                        win.paint_quad(
                            gpui::fill(rect(a, 0., (z - a).max(1.), h), rgba((p.accent << 8) | 24))
                                .corner_radii(px(6.)),
                        );
                        if envelope.is_empty() {
                            win.paint_quad(gpui::fill(
                                rect(0., h / 2. - 1., w, 2.),
                                rgba((p.text_muted << 8) | 85),
                            ));
                            win.paint_quad(gpui::fill(
                                rect(a, h / 2. - 1., (z - a).max(1.), 2.),
                                rgb(p.accent),
                            ));
                        } else {
                            let n = envelope.len().min((w / 3.5) as usize);
                            for k in 0..n {
                                let value = envelope[k * envelope.len() / n];
                                let x = w * (k as f32 + 0.5) / n as f32;
                                let level = (h * 0.78 * (f32::from(value) / 255.).sqrt()).max(2.);
                                let color = if x >= a && x <= z {
                                    rgb(p.accent)
                                } else {
                                    rgba((p.text_muted << 8) | 86)
                                };
                                win.paint_quad(
                                    gpui::fill(rect(x - 1., (h - level) / 2., 2., level), color)
                                        .corner_radii(px(1.)),
                                );
                            }
                        }
                        for x in [a, z] {
                            win.paint_quad(gpui::fill(rect(x - 1., 0., 2., h), rgb(p.accent)));
                        }
                        if let Some(t) = time {
                            win.paint_quad(gpui::fill(
                                rect((t.clamp(0., 1.) as f32) * w - 1., 0., 2., h),
                                rgb(0xdf7843),
                            ));
                        }
                    },
                )
                .w_full()
                .flex_1()
                .min_h_0(),
            )
            .when(caption, |d| {
                d.child(
                    div()
                        .w_full()
                        .h(px(31.))
                        .truncate()
                        .text_center()
                        .font_weight(FontWeight::MEDIUM)
                        .text_size(px(15.))
                        .text_color(rgb(p.accent))
                        .child(detail),
                )
            })
            .into_any_element()
    }

    fn clip_shelf(&self, w: f32, h: f32, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette();
        let i = self.clips.selected;
        let Some(item) = self.clips.db.items.get(i) else {
            return self.no_clips(cx);
        };
        let compact = w < 650.;
        let pending = self.clips.pending;
        let message = match pending {
            Some(Action::Delete) => crate::ui_format!("移除「{}」？原曲不受影响", "Remove “{}”? The original track will stay intact.", item.name),
            Some(Action::Relink) => self.current_track().map_or_else(
                || crate::i18n::text("请先播放要关联的本地曲目", "Play the local track you want to link.").to_owned(),
                |t| crate::ui_format!("改为「{}」？确认后请校对时间再保存", "Relink to “{}”? Check the timing before saving.", t.title),
            ),
            None => {
                if item.note.is_empty() {
                    item.summary()
                } else {
                    item.note.clone()
                }
            }
        };
        let bar = if let Some(action) = pending {
            row(32.)
                .child(label(message, p.text))
                .child(self.clip_button(
                    "clip:cancel",
                    crate::i18n::text("取消", "Cancel"),
                    Ghost,
                    |s, _| s.clips.pending = None,
                    cx,
                ))
                .child(self.clip_button(
                    "clip:confirm",
                    if action == Action::Delete {
                        crate::i18n::text("确认移除", "Remove clip")
                    } else {
                        crate::i18n::text("校对时间", "Check timing")
                    },
                    Primary,
                    move |s, cx| s.clip_action(action, cx),
                    cx,
                ))
        } else {
            row(32.)
                .child(self.clip_button(
                    "clip:delete",
                    crate::i18n::text("移除", "Remove"),
                    Ghost,
                    |s, cx| s.clip_action(Action::Delete, cx),
                    cx,
                ))
                .child(self.clip_button(
                    "clip:relink",
                    if compact { crate::i18n::text("关联", "Link") } else { crate::i18n::text("重新关联", "Relink") },
                    Ghost,
                    |s, cx| s.clip_action(Action::Relink, cx),
                    cx,
                ))
                .child(self.clip_button(
                    "clip:edit",
                    crate::i18n::text("编辑", "Edit"),
                    Ghost,
                    move |s, cx| {
                        let Some(clip) = s.clips.db.items.get(i) else {
                            return;
                        };
                        if s.clip_for_track(clip).is_some() {
                            s.draft_for_source(clip.source.clone(), Some(i), cx);
                        } else {
                            s.clips.status = Some(crate::i18n::text("音源已变化，请重新关联", "Source changed. Relink this clip.").into());
                        }
                    },
                    cx,
                ))
                .child(div().flex_1())
                .when(self.listening.b.is_none(), |r| {
                    r.child(self.clip_button(
                        "clip:loop-saved",
                        if compact { crate::i18n::text("循环", "Loop") } else { crate::i18n::text("A–B 循环", "A–B loop") },
                        Secondary,
                        move |s, cx| {
                            s.listen_saved(i, Listen::Loop, cx);
                        },
                        cx,
                    ))
                })
                .child(self.clip_button(
                    "clip:lead",
                    crate::i18n::text("提前 2 秒", "2 s earlier"),
                    Secondary,
                    move |s, cx| {
                        s.listen_saved(i, Listen::Lead, cx);
                    },
                    cx,
                ))
                .child(self.clip_button(
                    "clip:play",
                    crate::i18n::text("播放", "Play"),
                    Primary,
                    move |s, cx| s.play_clip(i, cx),
                    cx,
                ))
        };
        let list = uniform_list(
            "clips:saved",
            self.clips.db.items.len(),
            cx.processor(move |s, range: Range<usize>, _, cx| {
                range
                    .filter_map(|idx| {
                        let item = s.clips.db.items.get(idx)?;
                        let here = idx == i;
                        let detail = if item.note.is_empty() {
                            item.summary()
                        } else {
                            format!("{}   ·   {}", item.summary(), item.note)
                        };
                        Some(
                            div()
                                .id(ElementId::named_usize("clips:item", idx))
                                .cursor_pointer()
                                .role(gpui::Role::Button)
                                .aria_label(item.name.clone())
                                .tab_index(0)
                                .w_full()
                                .h(px(if compact { 53. } else { 63. }))
                                .flex()
                                .items_center()
                                .px(px(10.))
                                .gap(px(12.))
                                .rounded(px(13.))
                                .aria_selected(here)
                                .focus_visible(move |r| r.bg(rgb(p.focus_ring).opacity(0.15)))
                                .feedback_radius(p.accent, here, s.reduced, 13.)
                                .child(
                                    div()
                                        .flex_none()
                                        .size(px(31.))
                                        .rounded_full()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(
                                            Icon::builtin(
                                                IconKind::WaveScan,
                                                16.,
                                                if here { p.accent } else { p.text_muted },
                                            )
                                            .into_element(),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .flex_col()
                                        .gap(px(2.))
                                        .child(
                                            div()
                                                .truncate()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_size(px(14.))
                                                .child(item.name.clone()),
                                        )
                                        .child(
                                            div()
                                                .truncate()
                                                .text_size(px(11.5))
                                                .text_color(rgb(p.text_muted))
                                                .child(detail),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex_none()
                                        .text_size(px(12.))
                                        .text_color(rgb(p.text_muted))
                                        .child(crate::ui_format!("{:.1} 秒", "{:.1} s", item.b - item.a)),
                                )
                                .on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                                    cx.stop_propagation();
                                    s.clips.select(idx);
                                    cx.notify();
                                }))
                                .into_any_element(),
                        )
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.clips.list)
        .with_sizing_behavior(ListSizingBehavior::Auto)
        .w_full()
        .flex_1()
        .min_h_0();
        let detail_h = (h
            - 48.
            - (self.clips.db.items.len() as f32 * if compact { 53. } else { 63. }).min(h * 0.51))
        .min(h * 0.73);
        div()
            .w_full()
            .h(px(h))
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(list)
            .when(detail_h >= 100., |d| {
                d.child(self.clip_details(item, detail_h))
            })
            .child(bar)
            .into_any_element()
    }
}

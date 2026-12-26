use forma_ui::ControlFeedback as _;
use super::{
    exchange::{Export, stamp},
    *,
};
use forma_ui::{
    Button,
    ButtonVariant::{self, *},
    ControlPalette,
};
use gpui::{
    AnyElement, Div, ElementId, FontWeight, ListSizingBehavior, Window, div, prelude::*, px, rgb,
    rgba, uniform_list,
};
use std::ops::Range;

fn ink(color: u32, strength: u32) -> gpui::Rgba {
    rgba(((color & 0x00ff_ffff) << 8) | strength)
}
fn row() -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .flex_wrap()
        .gap(px(5.))
}
fn hint(p: ControlPalette, label: impl Into<String>) -> Div {
    div()
        .text_size(px(12.))
        .text_color(rgb(p.text_muted))
        .child(label.into())
}
fn heading(p: ControlPalette, label: impl Into<String>) -> Div {
    div()
        .text_color(rgb(p.text))
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(px(14.))
        .child(label.into())
}
fn group() -> Div {
    div().flex().flex_col().flex_none().w_full().gap(px(7.))
}
fn choice(on: bool) -> ButtonVariant {
    if on { Tinted } else { Ghost }
}

impl AppState {
    fn workshop_button(
        &self,
        id: impl Into<ElementId>,
        label: impl Into<String>,
        v: ButtonVariant,
        action: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        cx: &Context<Self>,
    ) -> AnyElement {
        Button::new(id.into(), label)
            .variant(v)
            .on_click(cx.listener(move |s, _, w, cx| {
                cx.stop_propagation();
                action(s, w, cx);
                cx.notify();
            }))
            .into_animated_element(self.palette(), self.metrics(), self.reduced)
            .h(px(29.))
            .px(px(9.))
            .py_0()
            .text_size(px(12.))
            .flex_none()
            .into_any_element()
    }

    fn workshop_lines(&self, compact: bool, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette();
        let a = &self.workshop;
        let n = a.lines().len();
        if n == 0 {
            return div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_center()
                .child(hint(p, crate::i18n::text("暂无歌词，导入 LRC 或 TTML 开始校准", "Import LRC or TTML lyrics to adjust timing.")))
                .into_any_element();
        }
        let position = self.lyric_time();
        let live = a.draft.lyrics.active(position);
        uniform_list(
            "workshop:lines",
            n,
            cx.processor(move |s, r: Range<usize>, _, cx| {
                r.filter_map(|i| {
                    let l = s.workshop.lines().get(i)?;
                    let active = i == s.workshop.selected;
                    let mut details = String::new();
                    if let Some(part) = &l.song_part {
                        details.push_str(match part.as_str() {
                            "Chorus" => crate::i18n::text("副歌", "Chorus"),
                            "Pre-Chorus" | "PreChorus" => crate::i18n::text("预副歌", "Pre-chorus"),
                            "Intro" => crate::i18n::text("前奏", "Intro"),
                            "Outro" => crate::i18n::text("尾奏", "Outro"),
                            "Verse" => crate::i18n::text("主歌", "Verse"),
                            "Interlude" => crate::i18n::text("间奏", "Interlude"),
                            "Bridge" => crate::i18n::text("桥段", "Bridge"),
                            _ => part,
                        });
                    }
                    if let Some(agent) = &l.agent_id {
                        let voice = match agent.as_str() {
                            "v1" => crate::i18n::text("主唱 A", "Lead A"),
                            "v2" => crate::i18n::text("主唱 B", "Lead B"),
                            "group" => crate::i18n::text("合唱", "Group"),
                            _ => agent,
                        };
                        details.push_str(&format!("  {voice}"));
                    }
                    if let Some(shot) = l.framing {
                        details.push_str(&format!("  {}", shot.name()));
                    }
                    if details.trim().is_empty() {
                        details = l.translation.clone().unwrap_or_default();
                    }
                    let text = div()
                        .min_w_0()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .justify_center()
                        .child(
                            div()
                                .text_color(rgb(if active { p.accent } else { p.text }))
                                .text_size(px(if compact { 13. } else { 15. }))
                                .font_weight(if active {
                                    FontWeight::SEMIBOLD
                                } else {
                                    FontWeight::NORMAL
                                })
                                .truncate()
                                .child(if l.text == folia_core::INTERLUDE_TEXT {
                                    crate::i18n::text("器乐间奏", "Instrumental").to_owned()
                                } else {
                                    l.text.clone()
                                }),
                        )
                        .when(!compact && !details.trim().is_empty(), |d| {
                            d.child(hint(p, details).truncate())
                        });
                    Some(
                        div()
                            .id(ElementId::named_usize("workshop:line", i))
                            .role(gpui::Role::Button)
                            .aria_label(crate::ui_format!("选择第 {} 行 {}", "Select line {} · {}", i + 1, l.text))
                            .cursor_pointer()
                            .rounded(px(11.))
                            .flex()
                            .items_center()
                            .gap(px(9.))
                            .h(px(if compact { 39. } else { 54. }))
                            .w_full()
                            .pr(px(8.))
                            .aria_selected(active)
                            .tab_index(0)
                            .focus_visible(move |d| d.bg(rgb(p.focus_ring).opacity(0.15)))
                            .feedback_radius(p.accent, active, s.reduced, 11.)
                            .child(
                                div()
                                    .flex_none()
                                    .w(px(3.))
                                    .h(px(19.))
                                    .rounded_full()
                                    .when(live == Some(i), |d| d.bg(rgb(p.accent))),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .text_color(rgb(if active { p.accent } else { p.text_muted }))
                                    .font_family("Consolas")
                                    .text_size(px(if compact { 10.5 } else { 12. }))
                                    .child(stamp(l.start)),
                            )
                            .child(text)
                            .on_click(cx.listener(move |s, _, _, cx| {
                                if s.workshop.finish_text(cx) {
                                    s.workshop.select(i);
                                    s.workshop.message.clear();
                                }
                                cx.notify();
                            })),
                    )
                })
                .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&a.scroll)
        .with_sizing_behavior(ListSizingBehavior::Auto)
        .w_full()
        .flex_1()
        .min_h_0()
        .into_any_element()
    }

    fn text_panel(&self, compact: bool, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette();
        let a = &self.workshop;
        let Some(line) = a.lines().get(a.selected) else {
            return hint(p, crate::i18n::text("先在「对照」中选择要校准的歌词。", "Choose lyrics in Compare first.")).into_any_element();
        };
        let next = a.next_sung();
        let mut panel = group().gap(px(if compact { 8. } else { 15. }))
            .child(row().justify_between()
                .child(heading(p, crate::ui_format!("第 {} 行", "Line {}", a.selected + 1)))
                .child(hint(p, format!("{} – {}", stamp(line.start), stamp(line.end)))));
        let mut actions = row();
        if let Some(editor) = &a.editor {
            for (i, (field, caption)) in editor.fields.iter().zip(editing::captions()).enumerate() {
                panel = panel.child(group().gap(px(4.))
                    .child(hint(p, caption))
                    .child(div()
                        .id(ElementId::named_usize("ws:field", i))
                        .max_w_full()
                        .overflow_x_scroll()
                        .child(field.clone())));
            }
            actions = actions.child(self.workshop_button(
                "ws:apply-text",
                crate::i18n::text("写入草稿", "Apply to draft"),
                Tinted,
                |s, _, cx| { s.workshop.finish_text(cx); },
                cx,
            ));
        } else {
            panel = panel.child(hint(p, crate::i18n::text("器乐间奏", "Instrumental")));
        }
        if let Some(next) = next {
            actions = actions.child(self.workshop_button(
                "ws:next-line",
                crate::i18n::text("下一行", "Next line"),
                Secondary,
                move |s, _, cx| {
                    if s.workshop.finish_text(cx) {
                        s.workshop.select(next);
                    }
                },
                cx,
            ));
        }
        if a.text_pending(cx) {
            actions = actions.child(self.workshop_button(
                "ws:cancel-text",
                crate::i18n::text("取消", "Cancel"),
                Ghost,
                |s, _, _| {
                    s.workshop.editor = None;
                    s.workshop.message.clear();
                },
                cx,
            ));
        }
        panel.child(actions)
            .when(a.text_pending(cx) && !a.message.is_empty(), |d| {
                d.child(hint(p, a.message.clone()).text_color(rgb(p.error)))
            })
            .when(a.editor.is_some(), |d| d.child(hint(p, crate::i18n::text(
                "回车或换行时写入草稿。改动原文后请核对字时，译文和罗马音留空可删除。",
                "Press Enter or select another line to apply. Check word times after editing the lead. Clear either alternate field to remove it.",
            ))))
            .on_key_down(cx.listener(|s, event: &gpui::KeyDownEvent, window, cx| {
                let key = event.keystroke.key.as_str();
                let Some(editor) = &s.workshop.editor else { return };
                if editor.fields.iter().any(|field| field.read(cx).is_composing()) {
                    if key == "escape" {
                        cx.stop_propagation();
                    }
                    return;
                }
                if key == "enter" && !event.is_held {
                    cx.stop_propagation();
                    s.workshop.finish_text(cx);
                    cx.notify();
                } else if key == "tab" {
                    let index = editor.fields.iter().position(|f| f.read(cx).focus_handle().is_focused(window));
                    if let Some(index) = index {
                        let step = if event.keystroke.modifiers.shift { 2 } else { 1 };
                        editor.fields[(index + step) % 3].read(cx).focus_handle().focus(window, cx);
                        cx.stop_propagation();
                    }
                }
            }))
            .into_any_element()
    }

    fn mark_workshop_line(&mut self, advance: bool) {
        if !self.snapshot_matches_track(&self.snap) || !self.workshop_matches() {
            self.workshop.message = crate::i18n::text("请先播放本曲", "Play this track first").into();
            return;
        }
        self.workshop.mark(self.lyric_time(), advance);
    }

    fn timing_panel(&self, compact: bool, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette();
        let a = &self.workshop;
        let Some(l) = a.lines().get(a.selected) else {
            return hint(p, crate::i18n::text("先在「对照」中选择要校准的歌词。", "Choose lyrics in Compare first.")).into_any_element();
        };
        let t = a.target().unwrap_or(0.);
        let unit = if let Some(j) = a.glyph {
            crate::ui_format!("第 {} 字", "Word {}", j + 1)
        } else {
            crate::ui_format!("第 {} 行", "Line {}", a.selected + 1)
        };
        let rest = l.text == folia_core::INTERLUDE_TEXT;
        let clock = if rest { Vec::new() } else { glyph_clock(l) };
        let mut glyphs = row()
            .gap(px(if compact { 2. } else { 5. }))
            .child(self.workshop_button(
                "ws:line",
                crate::i18n::text("整行", "Line"),
                choice(a.glyph.is_none()),
                |s, _, _| s.workshop.glyph = None,
                cx,
            ));
        let current = a.glyph.unwrap_or(0);
        let first = current / 36 * 36;
        for (i, (_, _, text)) in clock.iter().enumerate().skip(first).take(36) {
            if !text.trim().is_empty() {
                glyphs = glyphs.child(self.workshop_button(
                    ElementId::named_usize("ws:glyph", i),
                    text.clone(),
                    choice(a.glyph == Some(i)),
                    move |s, _, _| s.workshop.glyph = Some(i),
                    cx,
                ));
            }
        }
        if first > 0 {
            glyphs = glyphs.child(self.workshop_button(
                "ws:gprev",
                crate::i18n::text("上一组", "Previous"),
                Secondary,
                move |s, _, _| s.workshop.glyph = Some(first - 36),
                cx,
            ));
        }
        if first + 36 < clock.len() {
            glyphs = glyphs.child(self.workshop_button(
                "ws:gnext",
                crate::i18n::text("下一组", "Next"),
                Secondary,
                move |s, _, _| s.workshop.glyph = Some(first + 36),
                cx,
            ));
        }
        let mut nudges = row().gap(px(if compact { 4. } else { 8. }));
        for (i, delta) in [-100i32, -10, 10, 100].into_iter().enumerate() {
            nudges = nudges.child(self.workshop_button(
                ElementId::named_usize("ws:change", i),
                format!("{delta:+}"),
                Secondary,
                move |s, _, _| s.workshop.nudge(f64::from(delta) / 1000.),
                cx,
            ));
        }
        let now = self.lyric_time();
        let span = (l.end - l.start).max(0.001);
        let mut strip = div()
            .relative()
            .h(px(if compact { 31. } else { 50. }))
            .w_full()
            .flex_none()
            .rounded(px(8.))
            .bg(ink(p.text, 12))
            .overflow_hidden();
        for (i, (start, end, text)) in clock.iter().enumerate().take(384) {
            let x = ((start - l.start) / span).clamp(0., 1.) as f32;
            let fraction = ((end - start) / span).max(0.) as f32;
            if fraction <= 0. || text.trim().is_empty() {
                continue;
            }
            let active = a.glyph == Some(i);
            strip = strip.child(
                div()
                    .id(ElementId::Name(format!("ws:interval:{}:{i}", a.selected).into()))
                    .absolute()
                    .left(gpui::relative(x))
                    .w(gpui::relative(fraction))
                    .h_full()
                    .overflow_hidden()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .role(gpui::Role::Button)
                    .aria_label(crate::ui_format!("{} 选择 {}", "{} select {}", stamp(*start), text))
                    .aria_selected(active)
                    // The grouped glyph buttons provide keyboard access to these same intervals.
                    .feedback_radius(if active { p.on_accent } else { p.accent }, false, self.reduced, 0.)
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.workshop.glyph = Some(i);
                        s.workshop.message.clear();
                        cx.notify();
                    }))
                    .border_r_1()
                    .border_color(ink(p.card, 196))
                    .when(active, |d| d.bg(rgb(p.accent)).text_color(rgb(p.on_accent)))
                    .when(!active, |d| {
                        d.text_color(rgb(p.text))
                            .bg(ink(
                                p.accent,
                                if now >= *start && now < *end { 75 } else { 27 },
                            ))
                    })
                    .when(width * fraction > if compact { 15. } else { 19. }, |d| {
                        d.text_size(px(if compact { 13. } else { 17. }))
                            .child(text.clone())
                    }),
            );
        }
        if l.start <= now && now <= l.end {
            strip = strip.child(
                div()
                    .absolute()
                    .left(gpui::relative(((now - l.start) / span) as f32))
                    .h_full()
                    .w(px(2.))
                    .bg(rgb(p.accent)),
            );
        }
        let unit = if rest { crate::i18n::text("器乐间奏", "Instrumental").into() } else { unit };
        div()
            .flex()
            .flex_col()
            .gap(px(if compact { 8. } else { 16. }))
            .child(
                group()
                    .gap(px(if compact { 3. } else { 8. }))
                    .when(!compact, |d| {
                        d.child(
                            div()
                                .text_size(px(21.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(p.text))
                                .truncate()
                                .child(if rest {
                                    crate::i18n::text("器乐间奏", "Instrumental").into()
                                } else {
                                    l.text.clone()
                                }),
                        )
                    })
                    .child(
                        row()
                            .justify_between()
                            .child(hint(p, crate::ui_format!("{unit}  ·  起点", "{unit}  ·  Start")))
                            .child(
                                div()
                                    .text_color(rgb(p.accent))
                                    .font_family("Consolas")
                                    .text_size(px(if compact { 18. } else { 24. }))
                                    .child(stamp(t)),
                            ),
                    )
                    .child(strip)
                    .child(
                        row()
                            .justify_between()
                            .child(hint(p, stamp(l.start)))
                            .child(hint(p, stamp(l.end))),
                    ),
            )
            .when(!rest, |d| {
                d.child(
                    group()
                        .when(!compact, |d| d.child(heading(p, crate::i18n::text("选择字或整行", "Select a word or line"))))
                        .child(glyphs),
                )
            })
            .child(
                group()
                    .when(!compact, |d| d.child(heading(p, crate::i18n::text("微调起点 · 毫秒", "Adjust start · ms"))))
                    .child(nudges.when(compact, |d| d.child(hint(p, "ms"))))
                    .child(
                        row()
                            .child(self.workshop_button(
                                "ws:hear",
                                crate::i18n::text("跳到起点", "Go to start"),
                                Tinted,
                                move |s, _, cx| s.commit_lyric_seek(t, cx),
                                cx,
                            ))
                            .child(self.workshop_button(
                                "ws:mark",
                                crate::i18n::text("对齐播放头", "Set to playhead"),
                                Secondary,
                                |s, _, _| s.mark_workshop_line(false),
                                cx,
                            ))
                            .when(!rest && a.glyph.is_none() && a.next_sung().is_some(), |d| {
                                d.child(self.workshop_button(
                                    "ws:mark-next",
                                    crate::i18n::text("对齐并下一行", "Set and advance"),
                                    Secondary,
                                    |s, _, _| s.mark_workshop_line(true),
                                    cx,
                                ))
                            }),
                    ),
            )
            .when(!compact, |d| {
                d.child(hint(
                    p,
                    crate::i18n::text("在时间轴上点选一个字，再微调起唱时间。移动整行会同时移动和声。", "Select a word on the timeline to adjust its start. Moving a line also moves its backing vocals."),
                ))
            })
            .into_any_element()
    }

    fn direct_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette();
        let a = &self.workshop;
        let mut panel = div().flex().flex_col().gap(px(17.));
        if let Some(line) = a.lines().get(a.selected) {
            let mut parts = row();
            for (j, (part, name)) in [
                (None, crate::i18n::text("无", "None")),
                (Some("Verse"), crate::i18n::text("主歌", "Verse")),
                (Some("Pre-Chorus"), crate::i18n::text("预副歌", "Pre-chorus")),
                (Some("Chorus"), crate::i18n::text("副歌", "Chorus")),
                (Some("Bridge"), crate::i18n::text("桥段", "Bridge")),
                (Some("Interlude"), crate::i18n::text("间奏", "Interlude")),
            ]
            .into_iter()
            .enumerate()
            {
                parts = parts.child(self.workshop_button(
                    ElementId::named_usize("ws:part", j),
                    name,
                    choice(line.song_part.as_deref() == part),
                    move |s, _, _| {
                        s.workshop.edit_line(|l| {
                            l.song_part = part.map(str::to_owned);
                            l.is_chorus = part == Some("Chorus");
                        });
                    },
                    cx,
                ));
            }
            let mut voices = row();
            for (j, (agent, name)) in [
                (None, crate::i18n::text("原声", "Original")),
                (Some("v1"), crate::i18n::text("主唱 A", "Lead A")),
                (Some("v2"), crate::i18n::text("主唱 B", "Lead B")),
                (Some("group"), crate::i18n::text("合唱", "Group")),
            ]
            .into_iter()
            .enumerate()
            {
                voices = voices.child(self.workshop_button(
                    ElementId::named_usize("ws:agent", j),
                    name,
                    choice(line.agent_id.as_deref() == agent),
                    move |s, _, _| {
                        s.workshop
                            .edit_line(|l| l.agent_id = agent.map(str::to_owned))
                    },
                    cx,
                ));
            }
            let mut shot = row();
            for (j, framing) in [
                None,
                Some(Framing::Wide),
                Some(Framing::Close),
                Some(Framing::Left),
                Some(Framing::Right),
            ]
            .into_iter()
            .enumerate()
            {
                shot = shot.child(self.workshop_button(
                    ElementId::named_usize("ws:shot", j),
                    framing.map_or(crate::i18n::text("自动", "Auto"), Framing::name),
                    choice(line.framing == framing),
                    move |s, _, _| s.workshop.edit_line(|l| l.framing = framing),
                    cx,
                ));
            }
            panel = panel
                .child(
                    group()
                        .child(heading(p, crate::ui_format!("第 {} 行  ·  段落", "Line {}  ·  Section", a.selected + 1)))
                        .child(parts),
                )
                .child(group().child(heading(p, crate::i18n::text("演唱者", "Voice"))).child(voices))
                .child(
                    group()
                        .child(heading(p, crate::i18n::text("本行构图", "Framing")))
                        .child(shot)
                        .child(hint(
                            p,
                            crate::i18n::text("演出主题中生效，经典、手写和减少动效模式沿用原有排版。", "Used by cinematic scenes. Scroll, handwriting and reduced motion keep their own layout."),
                        )),
                );
        }
        let (scene, _) = a.draft.scene.scene();
        let mut themes = row();
        for (i, style) in LyricStyle::CURATED.into_iter().enumerate() {
            themes = themes.child(self.workshop_button(
                ElementId::named_usize("ws:theme", i),
                style.name_zh(),
                choice(style == scene),
                move |s, _, _| {
                    let song = s.stage_song_id();
                    let a = &mut s.workshop;
                    a.remember_draft();
                    let mut saved = SavedScene::new(style, style.paired_backdrop(), song);
                    saved.performance = a.draft.scene.performance;
                    a.draft.scene = saved;
                    a.draft.edit_scene = true;
                },
                cx,
            ));
        }
        panel = panel.child(group().child(heading(p, crate::i18n::text("单曲主题", "Track scene"))).child(themes));
        if scene == LyricStyle::Mad {
            let mut elements = row();
            for (i, element) in MadElement::ALL.into_iter().enumerate() {
                elements = elements.child(self.workshop_button(
                    ElementId::named_usize("ws:motif", i),
                    element.label(),
                    choice(element == a.draft.element),
                    move |s, _, _| {
                        s.workshop.remember_draft();
                        s.workshop.draft.element = element;
                        s.workshop.draft.edit_scene = true;
                    },
                    cx,
                ));
            }
            panel = panel.child(group().child(heading(p, crate::i18n::text("MAD 元素", "MAD element"))).child(elements));
        }
        let mut performance = row();
        for version in [1u8, 2] {
            performance = performance.child(self.workshop_button(
                format!("ws:v{version}"),
                crate::ui_format!("编排 {version}", "Take {version}"),
                choice(a.draft.scene.performance.version.max(1) == version),
                move |s, _, _| {
                    s.workshop.remember_draft();
                    s.workshop.draft.scene.performance.version = version;
                    s.workshop.draft.edit_scene = true;
                },
                cx,
            ));
        }
        for (i, (value, label)) in [
            (Intensity::Static, crate::i18n::text("静态", "Still")),
            (Intensity::Gentle, crate::i18n::text("柔和", "Gentle")),
            (Intensity::Standard, crate::i18n::text("标准", "Standard")),
        ]
        .into_iter()
        .enumerate()
        {
            performance = performance.child(self.workshop_button(
                ElementId::named_usize("ws:intensity", i),
                label,
                choice(value == a.draft.scene.performance.intensity),
                move |s, _, _| {
                    s.workshop.remember_draft();
                    s.workshop.draft.scene.performance.intensity = value;
                    s.workshop.draft.edit_scene = true;
                },
                cx,
            ));
        }
        panel
            .child(group().child(heading(p, crate::i18n::text("编排与强度", "Motion and arrangement"))).child(performance))
            .into_any_element()
    }

    fn compare_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette();
        let a = &self.workshop;
        let s = &self.lyric_sources;
        let prefs = &s.preferences;
        let mut panel = div().flex().flex_col().gap(px(14.));
        let mut list = row();
        let mut sources = vec![];
        if let Some(lyrics) = &s.automatic {
            sources.push((
                crate::i18n::text("自动", "Auto"),
                SavedLyrics {
                    lyrics: lyrics.clone(),
                    label: crate::i18n::text("自动匹配", "Auto match").into(),
                },
            ));
        }
        for (label, source) in [
            (crate::i18n::text("已导入", "Imported"), prefs.source().imported.as_ref()),
            (crate::i18n::text("在线", "Online"), prefs.source().online.as_ref()),
            (crate::i18n::text("已校准", "Edited"), prefs.workshop_copy()),
            (crate::i18n::text("已载入", "Loaded"), a.imported.as_ref()),
            (crate::i18n::text("在线预览", "Preview"), s.preview.as_ref()),
        ] {
            if let Some(source) = source {
                sources.push((label, source.clone()));
            }
        }
        for (i, (name, source)) in sources.into_iter().enumerate() {
            let active = a
                .reference
                .as_ref()
                .is_some_and(|r| Arc::ptr_eq(&source.lyrics, &r.lyrics));
            list = list.child(self.workshop_button(
                ElementId::named_usize("ws:source", i),
                name,
                choice(active),
                move |s, _, _| {
                    s.workshop.reference = Some(source.clone());
                    s.workshop.message.clear();
                },
                cx,
            ));
        }
        panel = panel.child(group().child(heading(p, crate::i18n::text("对照来源", "Compare source"))).child(list));
        if let Some(source) = &a.reference {
            let lyrics = source.lyrics.clone();
            let n = lyrics.lines.len();
            let clock = if lyrics.word_timed {
                crate::i18n::text("逐字", "Word timing")
            } else {
                crate::i18n::text("逐行", "Line timing")
            };
            let mut reference = group().child(hint(p, source.label.clone())).child(
                row()
                    .child(heading(p, crate::ui_format!("{n} 行 · {clock}", "{n} lines · {clock}")))
                    .child(self.workshop_button(
                        "ws:replace",
                        crate::i18n::text("用此版", "Use this"),
                        Tinted,
                        move |s, _, _| {
                            let time = s.lyric_time();
                            let a = &mut s.workshop;
                            if !Arc::ptr_eq(&a.draft.lyrics, &lyrics) {
                                a.remember_draft();
                                a.draft.lyrics = lyrics.clone();
                                a.draft.edit_lyrics = true;
                            }
                            a.select_sung(time);
                            a.tab = Tab::Timing;
                        },
                        cx,
                    )),
            );
            let start = a.lines().get(a.selected).map_or(0., |l| l.start);
            let index = source.lyrics.active(start + 0.15).unwrap_or(0);
            for (i, l) in source
                .lyrics
                .lines
                .iter()
                .enumerate()
                .skip(index.saturating_sub(2))
                .take(5)
            {
                let t = l.start;
                reference = reference.child(
                    div()
                        .id(ElementId::named_usize("ws:ref", i))
                        .cursor_pointer()
                        .rounded(px(9.))
                        .p(px(7.))
                        .role(gpui::Role::Button)
                        .aria_label(crate::ui_format!("跳至 {} · {}", "Seek to {} · {}", stamp(t), l.text))
                        .aria_selected(i == index)
                        .tab_index(0)
                        .focus_visible(move |d| d.bg(rgb(p.focus_ring).opacity(0.15)))
                        .feedback(p.accent, i == index, self.reduced)
                        .child(hint(p, stamp(t)))
                        .child(div().text_size(px(14.)).text_color(rgb(p.text)).child(
                            if l.text == folia_core::INTERLUDE_TEXT {
                                crate::i18n::text("器乐间奏", "Instrumental").to_owned()
                            } else {
                                l.text.clone()
                            },
                        ))
                        .on_click(cx.listener(move |s, _, _, cx| s.commit_lyric_seek(t, cx))),
                );
            }
            panel = panel.child(reference);
        } else {
            panel = panel.child(hint(
                p,
                crate::i18n::text("导入歌词，或选取在线版本。对照栏会跟随左侧选中的时间。", "Import lyrics or choose an online version. Comparison follows the selected time."),
            ));
        }
        if self.netease.is_some() {
            panel = panel.child(row().child(self.workshop_button(
                "ws:search",
                if s.searching {
                    crate::i18n::text("正在搜索…", "Searching…")
                } else {
                    crate::i18n::text("查找在线版本", "Find online lyrics")
                },
                Secondary,
                |s, _, cx| s.search_lyric_versions(cx),
                cx,
            )));
        }
        if s.preview_loading {
            panel = panel.child(hint(p, crate::i18n::text("正在载入在线版本…", "Loading online lyrics…")));
        }
        if let Some(status) = &s.status {
            panel = panel.child(hint(p, status.clone()));
        }
        for song in s.candidates.iter().take(12) {
            let target = song.clone();
            panel = panel.child(
                div()
                    .id(ElementId::Name(format!("ws:version:{}:{}", song.provider, song.id).into()))
                    .role(gpui::Role::Button)
                    .aria_label(crate::ui_format!("试听歌词 {} · {}", "Preview lyrics for {} · {}", song.title, song.artist))
                    .tab_index(0)
                    .cursor_pointer()
                    .rounded(px(8.))
                    .p(px(6.))
                    .focus_visible(move |d| d.bg(rgb(p.focus_ring).opacity(0.15)))
                    .feedback_radius(p.accent, false, self.reduced, 8.)
                    .child(heading(p, format!("{} · {}",crate::catalog::short(&song.provider),song.title)).truncate())
                    .child(hint(p, format!("{} · {}", song.artist, song.album)))
                    .on_click(
                        cx.listener(move |s, _, _, cx| s.preview_lyric_version(target.clone(), cx)),
                    ),
            );
        }
        panel.into_any_element()
    }

    fn export_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette();
        let mut panel = div().flex().flex_col().gap(px(15.));
        for (i, (name, description, format)) in [
            (
                crate::i18n::text("保存歌词草稿", "Save lyric draft"),
                crate::i18n::text("Forma JSON 保留原文、译文、罗马音、精确字时、和声与分镜。导入后在「对照」中选择「用此版」继续编辑。", "Forma JSON keeps the text, translations, romanization, exact timing, backing vocals and shots. Import it and select “Use this” in Compare to resume editing."),
                Export::Draft,
            ),
            (
                crate::i18n::text("保存为 LRC", "Save LRC"),
                crate::i18n::text("主唱歌词与时间轴，已校准的字时以增强 LRC 导出。", "Lead vocals and timing. Edited word timing is saved as enhanced LRC."),
                Export::Lrc,
            ),
            (
                crate::i18n::text("保存为 TTML", "Save TTML"),
                crate::i18n::text("包含字时、段落、演唱者、翻译、罗马音和和声。", "Includes word timing, sections, voices, translations, romanization and harmonies."),
                Export::Ttml,
            ),
            (
                crate::i18n::text("分享演出配置", "Share scene"),
                crate::i18n::text("保存主题、编排、动效强度和分镜为 JSON，不含歌词、音频或文件路径。", "Save the theme, motion and shots as JSON. Lyrics, music and file paths are excluded."),
                Export::Scene,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            if !matches!(format, Export::Scene) && self.workshop.lines().is_empty() {
                continue;
            }
            panel = panel.child(
                group()
                    .child(row().child(self.workshop_button(
                        ElementId::named_usize("ws:export", i),
                        name,
                        Tinted,
                        move |s, w, cx| s.workshop_export(format, w, cx),
                        cx,
                    )))
                    .child(hint(p, description)),
            );
        }
        panel.child(hint(p,crate::i18n::text("导出保留草稿时间，不叠加播放器偏移。请保存为新文件。可通过顶部「导入」载入歌词或配置。", "Export uses draft times without the playback offset. Save to a new file. Use Import to load lyrics or a scene."))).into_any_element()
    }

    pub(crate) fn render_workshop(
        &mut self,
        w: f32,
        h: f32,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.lyric_sources.ready
            && !self.workshop.dirty
            && !self.workshop.text_pending(cx)
            && (!self.workshop_matches()
                || self.workshop.lines().is_empty()
                    && self.lyric_sources.current_lyrics().is_some()
                    && self.workshop.imported.is_none())
        {
            self.load_workshop();
        }
        let compact = w < 670. || h < 330.;
        let right_width = w * 0.54 - if compact { 15. } else { 36. };
        self.prepare_line_editor(right_width, cx);
        let p = self.palette();
        let a = &self.workshop;
        let pending = a.text_pending(cx);
        let dirty = a.dirty || pending;
        if !self.workshop_matches() {
            let message = if dirty {
                crate::ui_format!(
                    "已切换歌曲，《{}》的草稿已暂停。可导出草稿或切回原曲继续编辑。", "Draft for “{}” paused. Export it or return to that track to continue.",
                    a.title
                )
            } else if self.lyric_sources.key.is_none() {
                crate::i18n::text("请先选择歌曲，再导入歌词或编辑演出。", "Choose a track to import lyrics or edit a scene.").into()
            } else {
                crate::i18n::text("正在读取歌词…", "Reading lyrics…").into()
            };
            return div()
                .w_full()
                .h_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(10.))
                .child(hint(p, message))
                .when(dirty, |d| {
                    d.child(
                        row()
                            .when(!a.lines().is_empty(), |d| d.child(self.workshop_button(
                                "ws:rescue-draft",
                                crate::i18n::text("保存歌词草稿", "Save lyric draft"),
                                Tinted,
                                |s, w, cx| s.workshop_export(Export::Draft, w, cx),
                                cx,
                            ))
                            .child(self.workshop_button(
                                "ws:rescue",
                                crate::i18n::text("导出 TTML", "Export TTML"),
                                Secondary,
                                |s, w, cx| s.workshop_export(Export::Ttml, w, cx),
                                cx,
                            )))
                            .child(self.workshop_button(
                                "ws:config",
                                crate::i18n::text("导出配置", "Export scene"),
                                Secondary,
                                |s, w, cx| s.workshop_export(Export::Scene, w, cx),
                                cx,
                            ))
                            .child(self.workshop_button(
                                "ws:discard",
                                crate::i18n::text("放弃草稿", "Discard draft"),
                                Ghost,
                                |s, _, _| s.confirm_workshop_reset(),
                                cx,
                            )),
                    )
                    .child(hint(p, a.message.clone()))
                })
                .into_any_element();
        }
        let mut bar = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(if compact { 2. } else { 5. }))
            .flex_none()
            .w_full();
        for (i, (tab, label)) in [
            (Tab::Compare, crate::i18n::text("对照", "Compare")),
            (Tab::Text, crate::i18n::text("文本", "Text")),
            (Tab::Timing, crate::i18n::text("校时", "Timing")),
            (Tab::Direct, crate::i18n::text("分镜", "Shots")),
            (Tab::Export, crate::i18n::text("导出", "Export")),
        ]
        .into_iter()
        .enumerate()
        {
            bar = bar.child(self.workshop_button(
                ElementId::named_usize("ws:tab", i),
                label,
                choice(a.tab == tab),
                move |s, _, cx| {
                    if s.workshop.finish_text(cx) {
                        s.workshop.tab = tab;
                        s.workshop.message.clear();
                    }
                },
                cx,
            ));
        }
        bar = bar
            .child(div().flex_1())
            .child(self.workshop_button(
                "ws:import",
                crate::i18n::text("导入", "Import"),
                Secondary,
                |s, win, cx| s.workshop_import(win, cx),
                cx,
            ))
            .when(!a.undo.is_empty() || pending, |d| {
                d.child(self.workshop_button(
                    "ws:undo",
                    crate::i18n::text("撤销", "Undo"),
                    Ghost,
                    |s, _, cx| {
                        if s.workshop.finish_text(cx) {
                            s.workshop.undo();
                        }
                    },
                    cx,
                ))
            })
            .when(!pending && !a.redo.is_empty(), |d| {
                d.child(self.workshop_button(
                    "ws:redo",
                    crate::i18n::text("重做", "Redo"),
                    Ghost,
                    |s, _, _| s.workshop.redo(),
                    cx,
                ))
            })
            .child(self.workshop_button(
                "ws:save",
                if a.message == replace_prompt() {
                    crate::i18n::text("替换", "Replace")
                } else if compact {
                    crate::i18n::text("保存", "Save")
                } else {
                    crate::i18n::text("保存到本曲", "Save to track")
                },
                Primary,
                |s, _, cx| {
                    if !s.workshop.finish_text(cx) {
                        return;
                    }
                    if s.workshop.dirty {
                        s.commit_workshop(cx);
                    } else {
                        s.workshop.message = crate::i18n::text("当前版本已保存", "Saved").into();
                    }
                },
                cx,
            ));
        let right = match a.tab {
            Tab::Timing => self.timing_panel(compact, right_width, cx),
            Tab::Text => self.text_panel(compact, cx),
            Tab::Compare => self.compare_panel(cx),
            Tab::Direct => self.direct_panel(cx),
            Tab::Export => self.export_panel(cx),
        };
        let title = if dirty {
            crate::i18n::text("校准草稿", "Draft")
        } else if self.lyric_sources.preferences.workshop_active() {
            crate::i18n::text("工作室校准版", "Studio edit")
        } else if a.draft.lyrics.word_timed {
            crate::i18n::text("逐字歌词", "Word timing")
        } else {
            crate::i18n::text("逐行歌词", "Line timing")
        };
        let left = div()
            .flex()
            .flex_col()
            .flex_none()
            .w(px((w * 0.46).floor()))
            .h_full()
            .rounded(px(16.))
            .overflow_hidden()
            .p(px(if compact { 4. } else { 9. }))
            .bg(ink(p.text, 10))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .h(px(if compact { 30. } else { 39. }))
                    .flex_none()
                    .px(px(7.))
                    .child(heading(p, title).flex_1().min_w_0().truncate())
                    .child(hint(p, crate::ui_format!("{} 行", "{} lines", a.lines().len()))),
            )
            .child(self.workshop_lines(compact, cx));
        let right = div()
            .id(format!("ws:panel-{}-{}", a.tab as u8, a.serial))
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_y_scroll()
            .p(px(if compact { 5. } else { 11. }))
            .child(right);
        let mut status = if !a.message.is_empty() {
            a.message.clone()
        } else if dirty {
            crate::i18n::text("草稿仅暂存于本次会话", "Draft kept for this session only").into()
        } else if a.tab == Tab::Compare {
            crate::i18n::text("导入只用于对照，原文件保留", "Import to compare. The original stays unchanged.").into()
        } else if a.tab == Tab::Text {
            crate::i18n::text("保存到本曲后生效，原文件保留", "Save to track to apply. The original file is kept.").into()
        } else if a.tab == Tab::Direct {
            crate::i18n::text("选择歌词行，设置本行构图或整首歌的主题", "Select a lyric line for framing or choose a scene for the song.").into()
        } else if a.tab == Tab::Export {
            crate::i18n::text("导出为新文件，保留原件", "Export to a new file to keep the original.").into()
        } else {
            crate::i18n::text("点击歌词行或时间轴上的字进行校准", "Select a line or word to adjust timing.").into()
        };
        if self.lyric_sources.load_failed {
            status = crate::i18n::text("歌词记录读取失败，当前仅可导出", "Can’t read lyric data. Export only.").into();
        }
        let footer = div()
            .flex()
            .items_center()
            .gap(px(6.))
            .flex_none()
            .w_full()
            .child(self.workshop_button(
                "ws:play",
                if self.snap.playing {
                    crate::i18n::text("暂停", "Pause")
                } else {
                    crate::i18n::text("播放", "Play")
                },
                Tinted,
                |s, _, cx| s.toggle_play_in(false, cx),
                cx,
            ))
            .child(
                div()
                    .font_family("Consolas")
                    .text_size(px(12.))
                    .text_color(rgb(p.accent))
                    .child(stamp(self.lyric_time())),
            )
            .child(self.workshop_button(
                "ws:locate",
                crate::i18n::text("定位", "Locate"),
                Ghost,
                |s, _, cx| {
                    if s.workshop.finish_text(cx) {
                        s.workshop.select_sung(s.lyric_time());
                    }
                },
                cx,
            ))
            .child(hint(p, status).flex_1().min_w_0().truncate())
            .when(dirty, |d| {
                d.child(self.workshop_button(
                    "ws:reset",
                    crate::i18n::text("还原草稿", "Restore"),
                    Ghost,
                    |s, _, _| s.confirm_workshop_reset(),
                    cx,
                ))
            })
            .when(
                !dirty && self.lyric_sources.preferences.workshop_active(),
                |d| {
                    d.child(self.workshop_button(
                        "ws:original",
                        crate::i18n::text("切回原版", "Use original"),
                        Ghost,
                        |s, _, cx| {
                            let choice = s.lyric_sources.preferences.source().choice;
                            s.use_lyric_source(choice, cx);
                            s.load_workshop();
                        },
                        cx,
                    ))
                },
            );
        div()
            .flex()
            .flex_col()
            .w(px(w))
            .h(px(h))
            .gap(px(if compact { 6. } else { 12. }))
            .child(bar)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .gap(px(if compact { 5. } else { 14. }))
                    .child(left)
                    .child(right),
            )
            .child(footer)
            .into_any_element()
    }

    fn confirm_workshop_reset(&mut self) {
        let prompt = crate::i18n::text("再点一次放弃更改", "Click again to discard");
        if self.workshop.message == prompt {
            self.load_workshop();
        } else {
            self.workshop.message = prompt.into();
        }
    }
}

impl Framing {
    fn name(self) -> &'static str {
        match self {
            Self::Close => crate::i18n::text("近景", "Close"),
            Self::Wide => crate::i18n::text("远景", "Wide"),
            Self::Left => crate::i18n::text("偏左", "Left"),
            Self::Right => crate::i18n::text("偏右", "Right"),
        }
    }
}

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
            .pill()
            .on_click(cx.listener(move |s, _, w, cx| {
                cx.stop_propagation();
                action(s, w, cx);
                cx.notify();
            }))
            .into_element(self.palette(), self.metrics())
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
                .child(hint(p, "暂无歌词，导入 LRC 或 TTML 开始校准"))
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
                            "Chorus" => "副歌",
                            "Pre-Chorus" | "PreChorus" => "预副歌",
                            "Intro" => "前奏",
                            "Outro" => "尾奏",
                            "Verse" => "主歌",
                            "Interlude" => "间奏",
                            "Bridge" => "桥段",
                            _ => part,
                        });
                    }
                    if let Some(agent) = &l.agent_id {
                        let voice = match agent.as_str() {
                            "v1" => "主唱 A",
                            "v2" => "主唱 B",
                            "group" => "合唱",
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
                                    "器乐间奏".to_owned()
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
                            .aria_label(format!("选择第 {} 行 {}", i + 1, l.text))
                            .cursor_pointer()
                            .rounded(px(11.))
                            .flex()
                            .items_center()
                            .gap(px(9.))
                            .h(px(if compact { 39. } else { 54. }))
                            .w_full()
                            .pr(px(8.))
                            .when(active, |d| d.bg(ink(p.accent, 31)))
                            .hover(move |d| d.bg(ink(p.accent, 22)))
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
                                s.workshop.select(i);
                                s.workshop.message.clear();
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

    fn timing_panel(&self, compact: bool, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette();
        let a = &self.workshop;
        let Some(l) = a.lines().get(a.selected) else {
            return hint(p, "先在「对照」中选择要校准的歌词。").into_any_element();
        };
        let t = a.target().unwrap_or(0.);
        let unit = if let Some(j) = a.glyph {
            format!("第 {} 字", j + 1)
        } else {
            format!("第 {} 行", a.selected + 1)
        };
        let rest = l.text == folia_core::INTERLUDE_TEXT;
        let clock = if rest { Vec::new() } else { glyph_clock(l) };
        let mut glyphs = row()
            .gap(px(if compact { 2. } else { 5. }))
            .child(self.workshop_button(
                "ws:line",
                "整行",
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
                "上一组",
                Secondary,
                move |s, _, _| s.workshop.glyph = Some(first - 36),
                cx,
            ));
        }
        if first + 36 < clock.len() {
            glyphs = glyphs.child(self.workshop_button(
                "ws:gnext",
                "下一组",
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
                    .id(ElementId::named_usize("ws:interval", i))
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
                    .aria_label(format!("{} 选择 {}", stamp(*start), text))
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
                            .hover(move |d| d.bg(ink(p.accent, 55)))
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
        let unit = if rest { "器乐间奏".into() } else { unit };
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
                                    "器乐间奏".into()
                                } else {
                                    l.text.clone()
                                }),
                        )
                    })
                    .child(
                        row()
                            .justify_between()
                            .child(hint(p, format!("{unit}  ·  起点")))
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
                        .when(!compact, |d| d.child(heading(p, "选择字或整行")))
                        .child(glyphs),
                )
            })
            .child(
                group()
                    .when(!compact, |d| d.child(heading(p, "微调起点 · 毫秒")))
                    .child(nudges.when(compact, |d| d.child(hint(p, "ms"))))
                    .child(
                        row()
                            .child(self.workshop_button(
                                "ws:hear",
                                "跳到起点",
                                Tinted,
                                move |s, _, cx| s.commit_lyric_seek(t, cx),
                                cx,
                            ))
                            .child(self.workshop_button(
                                "ws:mark",
                                "对齐播放头",
                                Secondary,
                                move |s, _, _| {
                                    if !s.snapshot_matches_track(&s.snap) {
                                        s.workshop.message = "请先播放本曲".into();
                                        return;
                                    }
                                    let dt = s.lyric_time() - t;
                                    s.workshop.nudge(dt);
                                },
                                cx,
                            )),
                    ),
            )
            .when(!compact, |d| {
                d.child(hint(
                    p,
                    "在时间轴上点选一个字，再微调起唱时间。移动整行会同时移动和声。",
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
                (None, "无"),
                (Some("Verse"), "主歌"),
                (Some("Pre-Chorus"), "预副歌"),
                (Some("Chorus"), "副歌"),
                (Some("Bridge"), "桥段"),
                (Some("Interlude"), "间奏"),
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
                (None, "原声"),
                (Some("v1"), "主唱 A"),
                (Some("v2"), "主唱 B"),
                (Some("group"), "合唱"),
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
                    framing.map_or("自动", Framing::name),
                    choice(line.framing == framing),
                    move |s, _, _| s.workshop.edit_line(|l| l.framing = framing),
                    cx,
                ));
            }
            panel = panel
                .child(
                    group()
                        .child(heading(p, format!("第 {} 行  ·  段落", a.selected + 1)))
                        .child(parts),
                )
                .child(group().child(heading(p, "演唱者")).child(voices))
                .child(
                    group()
                        .child(heading(p, "本行构图"))
                        .child(shot)
                        .child(hint(
                            p,
                            "演出主题中生效，经典、手写和减少动效模式沿用原有排版。",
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
        panel = panel.child(group().child(heading(p, "单曲主题")).child(themes));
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
            panel = panel.child(group().child(heading(p, "MAD 元素")).child(elements));
        }
        let mut performance = row();
        for version in [1u8, 2] {
            performance = performance.child(self.workshop_button(
                format!("ws:v{version}"),
                format!("编排 {version}"),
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
            (Intensity::Static, "静态"),
            (Intensity::Gentle, "柔和"),
            (Intensity::Standard, "标准"),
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
            .child(group().child(heading(p, "编排与强度")).child(performance))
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
                "自动",
                SavedLyrics {
                    lyrics: lyrics.clone(),
                    label: "自动匹配".into(),
                },
            ));
        }
        for (label, source) in [
            ("已导入", prefs.imported.as_ref()),
            ("在线", prefs.online.as_ref()),
            ("已校准", prefs.workshop_copy()),
            ("已载入", a.imported.as_ref()),
            ("在线预览", s.preview.as_ref()),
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
        panel = panel.child(group().child(heading(p, "对照来源")).child(list));
        if let Some(source) = &a.reference {
            let lyrics = source.lyrics.clone();
            let n = lyrics.lines.len();
            let clock = if lyrics.word_timed {
                "逐字"
            } else {
                "逐行"
            };
            let mut reference = group().child(hint(p, source.label.clone())).child(
                row()
                    .child(heading(p, format!("{n} 行 · {clock}")))
                    .child(self.workshop_button(
                        "ws:replace",
                        "用此版",
                        Tinted,
                        move |s, _, _| {
                            let time = s.lyric_time();
                            let a = &mut s.workshop;
                            a.remember_draft();
                            a.draft.lyrics = lyrics.clone();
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
                        .when(i == index, |d| d.bg(ink(p.accent, 31)))
                        .hover(move |d| d.bg(ink(p.accent, 21)))
                        .child(hint(p, stamp(t)))
                        .child(div().text_size(px(14.)).text_color(rgb(p.text)).child(
                            if l.text == folia_core::INTERLUDE_TEXT {
                                "器乐间奏".to_owned()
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
                "导入歌词，或选取在线版本。对照栏会跟随左侧选中的时间。",
            ));
        }
        if self.netease.is_some() {
            panel = panel.child(row().child(self.workshop_button(
                "ws:search",
                if s.searching {
                    "正在搜索…"
                } else {
                    "查找在线版本"
                },
                Secondary,
                |s, _, cx| s.search_lyric_versions(cx),
                cx,
            )));
        }
        if s.preview_loading {
            panel = panel.child(hint(p, "正在载入在线版本…"));
        }
        if let Some(status) = &s.status {
            panel = panel.child(hint(p, status.clone()));
        }
        for (i, song) in s.candidates.iter().enumerate().take(12) {
            let target = song.clone();
            panel = panel.child(
                div()
                    .id(ElementId::named_usize("ws:version", i))
                    .cursor_pointer()
                    .rounded(px(8.))
                    .p(px(6.))
                    .hover(move |d| d.bg(ink(p.accent, 18)))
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
                "保存为 LRC",
                "主唱歌词与时间轴，已校准的字时以增强 LRC 导出。",
                Export::Lrc,
            ),
            (
                "保存为 TTML",
                "包含字时、段落、演唱者、翻译、罗马音和和声。",
                Export::Ttml,
            ),
            (
                "分享演出配置",
                "保存主题、编排、动效强度和分镜为 JSON，不含歌词、音频或文件路径。",
                Export::Scene,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            if i != 2 && self.workshop.lines().is_empty() {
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
        panel.child(hint(p,"导出保留草稿时间，不叠加播放器偏移。请保存为新文件。可通过顶部「导入」载入歌词或配置。")).into_any_element()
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
            && (!self.workshop_matches()
                || self.workshop.lines().is_empty()
                    && self.lyric_sources.current_lyrics().is_some()
                    && self.workshop.imported.is_none())
        {
            self.load_workshop();
        }
        let p = self.palette();
        let a = &self.workshop;
        let compact = w < 670. || h < 330.;
        if !self.workshop_matches() {
            let message = if a.dirty {
                format!(
                    "已切换歌曲，《{}》的草稿已暂停。可导出草稿或切回原曲继续编辑。",
                    a.title
                )
            } else if self.lyric_sources.key.is_none() {
                "请先选择歌曲，再导入歌词或编辑演出。".into()
            } else {
                "正在读取歌词…".into()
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
                .when(a.dirty, |d| {
                    d.child(
                        row()
                            .child(self.workshop_button(
                                "ws:rescue",
                                "导出 TTML",
                                Secondary,
                                |s, w, cx| s.workshop_export(Export::Ttml, w, cx),
                                cx,
                            ))
                            .child(self.workshop_button(
                                "ws:config",
                                "导出配置",
                                Secondary,
                                |s, w, cx| s.workshop_export(Export::Scene, w, cx),
                                cx,
                            ))
                            .child(self.workshop_button(
                                "ws:discard",
                                "放弃草稿",
                                Ghost,
                                |s, _, _| s.load_workshop(),
                                cx,
                            )),
                    )
                    .child(hint(p, a.message.clone()))
                })
                .into_any_element();
        }
        let mut bar = div()
            .flex()
            .items_center()
            .gap(px(if compact { 2. } else { 5. }))
            .flex_none()
            .w_full();
        for (i, (tab, label)) in [
            (Tab::Compare, "对照"),
            (Tab::Timing, "校时"),
            (Tab::Direct, "分镜"),
            (Tab::Export, "导出"),
        ]
        .into_iter()
        .enumerate()
        {
            bar = bar.child(self.workshop_button(
                ElementId::named_usize("ws:tab", i),
                label,
                choice(a.tab == tab),
                move |s, _, _| {
                    s.workshop.tab = tab;
                    s.workshop.message.clear();
                },
                cx,
            ));
        }
        bar = bar
            .child(div().flex_1())
            .child(self.workshop_button(
                "ws:import",
                "导入",
                Secondary,
                |s, win, cx| s.workshop_import(win, cx),
                cx,
            ))
            .when(!a.undo.is_empty(), |d| {
                d.child(self.workshop_button(
                    "ws:undo",
                    "撤销",
                    Ghost,
                    |s, _, _| s.workshop.undo(),
                    cx,
                ))
            })
            .child(self.workshop_button(
                "ws:save",
                if compact { "保存" } else { "保存到本曲" },
                Primary,
                |s, _, cx| {
                    if s.workshop.dirty {
                        s.commit_workshop(cx);
                    } else {
                        s.workshop.message = "当前版本已保存".into();
                    }
                },
                cx,
            ));
        let right = match a.tab {
            Tab::Timing => {
                self.timing_panel(compact, w * 0.54 - if compact { 15. } else { 36. }, cx)
            }
            Tab::Compare => self.compare_panel(cx),
            Tab::Direct => self.direct_panel(cx),
            Tab::Export => self.export_panel(cx),
        };
        let title = if a.dirty {
            "校准草稿"
        } else if self.lyric_sources.preferences.workshop_active() {
            "工作室校准版"
        } else if a.draft.lyrics.word_timed {
            "逐字歌词"
        } else {
            "逐行歌词"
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
                    .child(hint(p, format!("{} 行", a.lines().len()))),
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
        } else if a.dirty {
            "草稿仅暂存于本次会话".into()
        } else if a.tab == Tab::Compare {
            "导入只用于对照，原文件保留".into()
        } else if a.tab == Tab::Direct {
            "选择歌词行，设置本行构图或整首歌的主题".into()
        } else if a.tab == Tab::Export {
            "导出为新文件，保留原件".into()
        } else {
            "点击歌词行或时间轴上的字进行校准".into()
        };
        if self.lyric_sources.load_failed {
            status = "歌词记录读取失败，当前仅可导出".into();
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
                    "暂停"
                } else {
                    "播放"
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
                "定位",
                Ghost,
                |s, _, _| {
                    s.workshop.select_sung(s.lyric_time());
                },
                cx,
            ))
            .child(hint(p, status).flex_1().min_w_0().truncate())
            .when(a.dirty, |d| {
                d.child(self.workshop_button(
                    "ws:reset",
                    "还原草稿",
                    Ghost,
                    |s, _, _| {
                        if s.workshop.message == "再点一次放弃更改" {
                            s.load_workshop();
                        } else {
                            s.workshop.message = "再点一次放弃更改".into();
                        }
                    },
                    cx,
                ))
            })
            .when(
                !a.dirty && self.lyric_sources.preferences.workshop_active(),
                |d| {
                    d.child(self.workshop_button(
                        "ws:original",
                        "切回原版",
                        Ghost,
                        |s, _, cx| {
                            let choice = s.lyric_sources.preferences.choice;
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
}

impl Framing {
    fn name(self) -> &'static str {
        match self {
            Self::Close => "近景",
            Self::Wide => "远景",
            Self::Left => "偏左",
            Self::Right => "偏右",
        }
    }
}

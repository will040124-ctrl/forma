//! The settings card and its full page share one navigation model.
//! Render only the active section. Listing a library or changing materials
//! shouldn't allocate EQ controls and meter paths on every frame.
use super::*;
use gpui::{Animation, AnimationExt, ease_out_quint};
use std::time::Duration;

mod profiles;
mod rail;
mod sources;

const SECTIONS: [(&str, &str, IconKind); 6] = [
    ("输出", "音频输出", IconKind::VolumeHigh),
    ("调音", "声音调校", IconKind::Sliders),
    ("外观", "外观材质", IconKind::Image),
    ("演出", "演出歌词", IconKind::Lyrics),
    ("曲库", "曲库管理", IconKind::Folder),
    ("音源", "音乐源", IconKind::Disc),
];

fn column() -> gpui::Div {
    div().min_w_0().flex().flex_col().gap(px(12.))
}

fn pair(width: f32, a: impl IntoElement, b: impl IntoElement) -> AnyElement {
    if width >= 790. {
        let w = (width - 12.) / 2.;
        div()
            .w_full()
            .flex()
            .items_start()
            .gap(px(12.))
            .child(column().w(px(w)).child(a))
            .child(column().w(px(w)).child(b))
            .into_any_element()
    } else {
        column().w_full().child(a).child(b).into_any_element()
    }
}

fn group(p: ControlPalette, icon: IconKind, title: &'static str) -> gpui::Div {
    div()
        .w_full()
        .flex_none()
        .relative()
        .rounded(px(RadiusScale::TILE))
        .p(px(15.))
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(continuous_background(
            RadiusScale::TILE,
            color_alpha(p.card, if p.is_dark() { 167 } else { 193 }),
        ))
        .border_1()
        .border_color(rgba(p.elevation().cap_border))
        .child(
            div()
                .flex()
                .gap(px(8.))
                .items_center()
                .child(
                    div()
                        .size(px(27.))
                        .rounded(px(9.))
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .bg(rgba((p.accent << 8) | 24))
                        .child(Icon::builtin(icon, 15., p.accent).into_element()),
                )
                .child(
                    div()
                        .text_size(px(15.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.text))
                        .child(title),
                ),
        )
}

fn note(p: ControlPalette, label: impl Into<String>) -> gpui::Div {
    div()
        .text_size(px(12.))
        .line_height(px(18.))
        .text_color(rgb(p.glass_text_muted()))
        .child(label.into())
}

fn item(p: ControlPalette, label: &'static str, control: impl IntoElement) -> gpui::Div {
    div()
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(8.))
        .child(
            div()
                .flex_none()
                .text_size(px(13.))
                .text_color(rgb(p.text))
                .child(label),
        )
        .child(control)
}

fn actions() -> gpui::Div {
    div().flex().flex_wrap().items_center().gap(px(6.))
}

impl AppState {
    pub(super) fn settings_nav(&mut self, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let labels = SECTIONS
            .iter()
            .map(|&(compact, full, _)| {
                if width >= 575. {
                    full.into()
                } else {
                    compact.into()
                }
            })
            .collect();
        let nav = Tabs::new(
            "prefs:nav".into(),
            labels,
            self.settings_section,
            &self.focus.get("prefs.nav", cx),
            |s: &mut Self, i, _, cx| {
                s.pick_preference(i, cx);
            },
        )
        .variant(TabsVariant::Segmented)
        .reduced_motion(self.reduced);
        let nav = if width >= 690. {
            nav.leading(
                SECTIONS
                    .iter()
                    .map(|&(_, _, k)| Some(TabLeading::Icon(IconSource::builtin(k))))
                    .collect(),
            )
        } else {
            nav
        };
        div()
            .w(px(width))
            .flex_none()
            .child(nav.into_element(self.palette(), self.metrics(), cx))
            .into_any_element()
    }

    pub(super) fn render_settings_body(
        &mut self,
        width: f32,
        p: ControlPalette,
        metrics: ControlMetrics,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let index = self.settings_section;
        let page = match index {
            1 => column()
                .w_full()
                .child(self.device_tuning_header(p, metrics, cx))
                .child(self.render_dsp_controls("hub", width, cx))
                .into_any_element(),
            2 => self.appearance_preferences(width, p, metrics, cx),
            3 => self.scene_preferences(width, p, metrics, window, cx),
            4 => self.library_preferences(width, p, metrics, cx),
            5 => self.source_preferences(width, p, metrics, cx),
            _ => {
                let out = Button::new("prefs:details".into(), "输出详情")
                    .leading_icon(IconSource::builtin(IconKind::WaveScan), 14.)
                    .variant(ButtonVariant::Tinted)
                    .pill()
                    .focus(&self.focus.get("hub.tool.out", cx))
                    .on_click(cx.listener(|s, _, _, cx| {
                        let trigger = s.focus.get("hub.tool.out", cx);
                        s.dialog_focus_pending = true;
                        s.overlay.update(cx, |o, cx| o.open(&trigger, cx));
                        cx.notify();
                    }))
                    .into_element(p, metrics);
                let left = group(p, IconKind::VolumeHigh, "输出设备")
                    .child(self.render_output_settings(out, cx))
                    .child(note(
                        p,
                        if self.audio_output.mode == forma_audio::OutputMode::Exclusive {
                            "播放时优先使用独占。若设备不支持当前格式，将尝试共享输出。"
                        } else {
                            "允许其他应用同时播放。Windows 按系统混音格式输出。"
                        },
                    ));
                let left = column()
                    .child(left)
                    .child(self.device_profile_controls(width, p, metrics, cx))
                    .when(std::mem::take(&mut self.reveal_device_profiles), |col| {
                        // Measure the two output cards in the same layout. This
                        // also works when no display-link callback is scheduled.
                        let scroll = self.hub_settings_scroll.clone();
                        col.on_children_prepainted(move |cards, w, cx| {
                            let [output, profiles] = cards.as_slice() else {
                                return;
                            };
                            let delta = profiles.origin.y - output.origin.y;
                            let scroll = scroll.clone();
                            w.defer(cx, move |w, _| {
                                let y = delta.min(scroll.max_offset().y).max(px(0.));
                                scroll.set_offset(gpui::point(px(0.), -y));
                                w.refresh();
                            });
                        })
                    });
                let selected = self
                    .selected
                    .filter(|_| self.now_online.is_none() && self.pending_online.is_none())
                    .and_then(|i| self.tracks.get(i).map(|t| (i, t)));
                let right = column()
                    .w_full()
                    .when_some(selected, |d, (i, t)| {
                        d.child(
                            group(p, IconKind::Disc, "所选曲目").child(
                                div()
                                    .w_full()
                                    .flex()
                                    .items_center()
                                    .gap(px(12.))
                                    .child(self.shelf_sleeve(self.cover_of(i), Some(i), 54.))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .flex()
                                            .flex_col()
                                            .gap(px(4.))
                                            .child(
                                                div()
                                                    .truncate()
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_size(px(16.))
                                                    .text_color(rgb(p.text))
                                                    .child(t.title.clone()),
                                            )
                                            .child(
                                                note(
                                                    p,
                                                    format!(
                                                        "{} · {} · {}",
                                                        t.artist,
                                                        t.spec.codec.to_ascii_uppercase(),
                                                        source_resolution(&t.spec)
                                                    ),
                                                )
                                                .truncate(),
                                            ),
                                    ),
                            ),
                        )
                    })
                    .child(self.render_signal_path(None))
                    .child(self.output_explanation());
                pair(width, left, right)
            }
        };
        let content = div().relative().w_full().pb(px(16.)).child(page);
        let content = if self.reduced {
            content.into_any_element()
        } else {
            content
                .with_animation(
                    ElementId::named_usize("prefs:reveal", index),
                    Animation::new(Duration::from_millis(225)).with_easing(ease_out_quint()),
                    |d, t| d.top(px((1. - t) * 12.)).opacity(0.13 + 0.87 * t),
                )
                .into_any_element()
        };
        div()
            .id("hub:settings:scroll")
            .relative()
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.hub_settings_scroll)
            .child(content)
            .into_any_element()
    }

    fn appearance_preferences(
        &mut self,
        width: f32,
        p: ControlPalette,
        m: ControlMetrics,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = Tabs::new(
            "prefs:colors".into(),
            vec!["暖白".into(), "深色".into()],
            usize::from(!self.theme_light),
            &self.focus.get("prefs.colors", cx),
            |s: &mut Self, i, _, cx| {
                if s.theme_light != (i == 0) {
                    s.theme_light = i == 0;
                    s.save_settings();
                    cx.notify();
                }
            },
        )
        .variant(TabsVariant::Segmented)
        .reduced_motion(self.reduced)
        .into_element(p, m, cx);
        let motion = PillSwitch::new(
            "prefs:motion".into(),
            self.reduced,
            &self.focus.get("prefs.motion", cx),
        )
        .label("减少动效")
        .reduced_motion(self.reduced)
        .on_toggle(|s: &mut Self, on, _, cx| {
            s.reduced = on;
            s.save_settings();
            cx.notify()
        })
        .into_element(p, m, cx);
        let color = if (440. ..790.).contains(&width) {
            div()
                .w_full()
                .p(px(12.))
                .flex()
                .gap(px(18.))
                .items_center()
                .rounded(px(RadiusScale::TILE))
                .bg(rgba(p.glass().plate_sub_tint))
                .child(div().flex_1().min_w_0().child(item(
                    p,
                    "界面主题",
                    div().w(px(138.)).child(theme),
                )))
                .child(div().w(px(133.)).child(item(p, "减少动效", motion)))
        } else {
            group(p, IconKind::Sparkles, "主题与动效")
                .child(item(p, "界面主题", div().w(px(164.)).child(theme)))
                .child(item(p, "减少动效", motion))
        };
        let name = self
            .backdrop_error
            .clone()
            .or_else(|| {
                self.backdrop_path.as_deref().map(|path| {
                    let mut label = path
                        .file_name()
                        .unwrap_or(path.as_os_str())
                        .to_string_lossy()
                        .into_owned();
                    if let Some(image) = &self.backdrop_image {
                        let size = image.size(0);
                        label.push_str(&format!(" · {} × {}", size.width.0, size.height.0));
                        if image.frame_count() > 1 {
                            label.push_str(" · 动图");
                        }
                    }
                    label
                })
            })
            .unwrap_or_else(|| "默认背景".to_owned());
        let mut background = group(p, IconKind::Image, "画布背景")
            .child(note(
                p,
                if self.desktop_backdrop {
                    "透出 Windows 桌面".to_owned()
                } else {
                    name
                },
            ))
            .child(
                actions()
                    .child(
                        Button::new(
                            "prefs:wallpaper".into(),
                            if cfg!(windows) {
                                "选择图片或 MP4"
                            } else {
                                "选择图片或动图"
                            },
                        )
                        .variant(ButtonVariant::Secondary)
                        .pill()
                        .on_click(cx.listener(|s, _, window, cx| s.pick_backdrop(window, cx)))
                        .into_element(p, m),
                    )
                    .child(
                        Button::new("prefs:reset-wallpaper".into(), "恢复默认")
                            .variant(ButtonVariant::Ghost)
                            .pill()
                            .on_click(cx.listener(|s, _, _, cx| s.clear_backdrop(cx)))
                            .into_element(p, m),
                    ),
            );
        #[cfg(windows)]
        {
            background = background.child(item(
                p,
                "透出桌面",
                PillSwitch::new(
                    "prefs:desktop".into(),
                    self.desktop_backdrop,
                    &self.focus.get("prefs.desktop", cx),
                )
                .label("透出桌面")
                .reduced_motion(self.reduced)
                .on_toggle(|s: &mut Self, _, _, cx| s.toggle_desktop_backdrop(cx))
                .into_element(p, m, cx),
            ));
            if self
                .backdrop_path
                .as_deref()
                .is_some_and(crate::video_backdrop::is_video)
            {
                background = background.child(item(
                    p,
                    "视频省资源模式",
                    PillSwitch::new(
                        "prefs:video".into(),
                        self.video_backdrop_save_resources,
                        &self.focus.get("prefs.video", cx),
                    )
                    .label("视频省资源模式")
                    .reduced_motion(self.reduced)
                    .on_toggle(|s: &mut Self, on, _, cx| {
                        s.video_backdrop_save_resources = on;
                        s.save_settings();
                        cx.notify();
                    })
                    .into_element(p, m, cx),
                ));
            }
        }
        let mut left = column().child(color).child(background);
        #[cfg(windows)]
        if crate::desktop::available(cx) {
            left = left.child(
                group(p, IconKind::MiniPlayer, "桌面与快捷键").child(
                    actions()
                        .child(
                            Button::new("prefs:hotkeys".into(), "托盘与全局快捷键")
                                .variant(ButtonVariant::Secondary)
                                .pill()
                                .on_click(|_, _, cx| crate::desktop::open_settings(cx))
                                .into_element(p, m),
                        )
                        .child(
                            Button::new(
                                "prefs:mini".into(),
                                if crate::desktop::mini_open(cx) {
                                    "关闭迷你播放器"
                                } else {
                                    "迷你播放器"
                                },
                            )
                            .variant(ButtonVariant::Ghost)
                            .pill()
                            .on_click(
                                cx.listener(|_, _, win, cx| crate::desktop::toggle_mini(win, cx)),
                            )
                            .into_element(p, m),
                        ),
                ),
            );
        }
        let target = self.settings_surface;
        let mut surfaces = actions();
        for (i, t) in SurfaceTarget::ALL.into_iter().enumerate() {
            surfaces = surfaces.child(
                Button::new(ElementId::named_usize("prefs:target", i), t.label())
                    .variant(if target == t {
                        ButtonVariant::Primary
                    } else {
                        ButtonVariant::Secondary
                    })
                    .pill()
                    .focus(&self.focus.get(&format!("prefs.target.{i}"), cx))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.settings_surface = t;
                        cx.notify();
                    }))
                    .into_element(p, m)
                    .px(px(10.))
                    .py(px(5.))
                    .text_size(px(12.)),
            );
        }
        let mut material = group(p, IconKind::Sparkles, "分区材质")
            .child(surfaces)
            .child(div().w_full().h(px(1.)).bg(rgba(p.elevation().hairline)))
            .child(item(
                p,
                target.label(),
                Button::new("prefs:material-reset".into(), "恢复此处默认")
                    .variant(ButtonVariant::Ghost)
                    .pill()
                    .disabled(
                        self.surfaces.get(target)
                            == crate::surface_preferences::SurfacePreferences::default()
                                .get(target),
                    )
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.surfaces.set(
                            target,
                            crate::surface_preferences::SurfacePreferences::default().get(target),
                        );
                        s.save_settings();
                        cx.notify();
                    }))
                    .into_element(p, m)
                    .text_size(px(11.)),
            ));
        for line in SurfaceMaterial::ALL.chunks(3) {
            let mut row = div().flex().gap(px(7.)).w_full();
            for &mat in line {
                let selected = mat == self.surfaces.get(target);
                let id = format!("prefs:material:{}", mat.id());
                let swatch = GlassSheet::new(
                    ElementId::Name(format!("{id}.sample").into()),
                    GlassTier::Card,
                )
                .material(mat)
                .radius(10.)
                .backdrop(self.surface_backdrop(false));
                row = row.child(
                    div()
                        .id(id)
                        .tab_index(0)
                        .role(gpui::Role::RadioButton)
                        .aria_label(mat.name_zh())
                        .aria_toggled(if selected {
                            gpui::Toggled::True
                        } else {
                            gpui::Toggled::False
                        })
                        .cursor_pointer()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .p(px(4.))
                        .rounded(px(14.))
                        .border_1()
                        .border_color(color_alpha(p.accent, if selected { 215 } else { 0 }))
                        .hover(move |s| s.bg(rgba(p.elevation().well_hover)))
                        .focus_visible(move |s| s.border_color(rgb(p.focus_ring)))
                        .active(|s| s.opacity(0.8))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.surfaces.set(target, mat);
                            s.save_settings();
                            cx.notify();
                        }))
                        .child(
                            div()
                                .w_full()
                                .h(px(39.))
                                .relative()
                                .rounded(px(10.))
                                .bg(color_alpha(
                                    mat.tokens(self.theme_light).bloom_colors[0],
                                    64,
                                ))
                                .child(swatch.background(p))
                                .when(selected, |d| {
                                    d.child(
                                        div()
                                            .absolute()
                                            .right(px(5.))
                                            .top(px(5.))
                                            .size(px(17.))
                                            .rounded_full()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .bg(rgb(p.accent))
                                            .child(
                                                Icon::builtin(IconKind::Check, 11., p.on_accent)
                                                    .into_element(),
                                            ),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .w_full()
                                .text_center()
                                .text_size(px(12.))
                                .text_color(rgb(p.text))
                                .child(mat.name_zh()),
                        ),
                );
            }
            material = material.child(row);
        }
        pair(width, left, material)
    }

    fn scene_preferences(
        &mut self,
        width: f32,
        p: ControlPalette,
        m: ControlMetrics,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut scenes = group(p, IconKind::Sparkles, "演出场景");
        let pinned = self.track_visual.pinned();
        let local_auto = self.auto_scene.enabled && self.lyric_sources.local;
        let scope = if self.clips.scene_for(self.playback_generation).is_some() {
            "当前为片段演出，切换场景只影响这次播放。"
        } else if pinned {
            "仅修改当前歌曲的演出。"
        } else if local_auto || self.auto_scene.previewing() {
            "自动匹配已接管本次播放，手选场景可临时预览。"
        } else {
            "选择场景作为默认演出。"
        };
        scenes = scenes.child(note(p, scope));
        let generation = self.playback_generation;
        for styles in crate::lyrics_page::LyricStyle::CURATED.chunks(2) {
            let mut row = div().w_full().flex().gap(px(8.));
            for &style in styles {
                let selected = self.lyric_style == style;
                row = row.child(
                    div()
                        .id(format!("prefs:scene:{}", style.id()))
                        .tab_index(0)
                        .role(gpui::Role::RadioButton)
                        .aria_label(style.scene_label_zh())
                        .aria_toggled(if selected {
                            gpui::Toggled::True
                        } else {
                            gpui::Toggled::False
                        })
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .flex_1()
                        .min_w_0()
                        .gap(px(9.))
                        .rounded(px(13.))
                        .p(px(7.))
                        .border_1()
                        .bg(if selected {
                            color_alpha(p.accent, 22)
                        } else {
                            rgba(p.elevation().well_bg)
                        })
                        .border_color(color_alpha(p.accent, if selected { 160 } else { 0 }))
                        .hover(move |s| s.bg(rgba(p.elevation().well_hover)))
                        .focus_visible(move |s| s.border_color(rgb(p.focus_ring)))
                        .active(|s| s.opacity(0.8))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            if generation == s.playback_generation {
                                s.select_stage_scene(style, cx);
                            }
                        }))
                        .child(div().size(px(35.)).flex_none().child(
                            crate::immersive::scene_sample(style, true, cx.text_system()),
                        ))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(13.))
                                .text_color(rgb(p.text))
                                .child(style.name_zh()),
                        )
                        .when(selected, |d| {
                            d.child(Icon::builtin(IconKind::Check, 14., p.accent).into_element())
                        }),
                );
            }
            if styles.len() == 1 {
                row = row.child(div().flex_1().min_w_0().p(px(8.)));
            }
            scenes = scenes.child(row);
        }
        let matching = group(p, IconKind::WaveScan, "自动演出")
            .child(item(
                p,
                "根据歌曲匹配场景",
                PillSwitch::new(
                    "prefs:auto".into(),
                    self.auto_scene.enabled,
                    &self.focus.get("prefs.auto", cx),
                )
                .label("自动演出匹配")
                .reduced_motion(self.reduced)
                .on_toggle(|s: &mut Self, value, _, cx| s.set_auto_scene(value, cx))
                .into_element(p, m, cx),
            ))
            .child(note(
                p,
                format!(
                    "单曲设置优先。没有匹配结果时使用「{}」。",
                    self.track_visual.global_style().name_zh()
                ),
            ))
            .when_some(self.auto_scene.matched.filter(|_| !pinned), |d, pick| {
                d.child(note(
                    p,
                    format!("本次推荐 · {} · {}", pick.style.name_zh(), pick.reason),
                ))
            });
        let desktop = group(p, IconKind::Lyrics, "桌面歌词")
            .child(item(
                p,
                "独立显示",
                PillSwitch::new(
                    "prefs:lyrics".into(),
                    self.desktop_lyrics.is_some(),
                    &self.focus.get("prefs.lyrics", cx),
                )
                .label("桌面歌词")
                .reduced_motion(self.reduced)
                .on_toggle(|s: &mut Self, _, window, cx| s.toggle_desktop_lyrics(window, cx))
                .into_element(p, m, cx),
            ))
            .when(self.desktop_lyrics.is_some(), |d| {
                d.child(item(
                    p,
                    "锁定并穿透鼠标",
                    PillSwitch::new(
                        "prefs:lock".into(),
                        self.desktop_lyrics_locked,
                        &self.focus.get("prefs.lock", cx),
                    )
                    .label("锁定桌面歌词")
                    .reduced_motion(self.reduced)
                    .on_toggle(|s: &mut Self, on, _, cx| s.set_desktop_lyrics_locked(on, cx))
                    .into_element(p, m, cx),
                ))
            })
            .when(self.desktop_lyrics_error, |d| {
                d.child(note(p, "无法打开桌面歌词，请重试。").text_color(rgb(p.error)))
            });
        let mut display = group(p, IconKind::Tag, "歌词显示");
        for (id, title, value) in [
            ("prefs:translation", "译文", self.show_translation),
            ("prefs:romanization", "罗马音", self.show_romanization),
            ("prefs:word", "逐字高亮", self.word_reveal),
        ] {
            let control = PillSwitch::new(id.into(), value, &self.focus.get(id, cx))
                .label(title)
                .reduced_motion(self.reduced)
                .on_toggle(move |s: &mut Self, on, _, cx| {
                    match id {
                        "prefs:translation" => s.show_translation = on,
                        "prefs:romanization" => s.show_romanization = on,
                        _ => s.word_reveal = on,
                    }
                    s.save_settings();
                    cx.notify();
                })
                .into_element(p, m, cx);
            display = display.child(item(p, title, control));
        }
        let mut right = column();
        let style = self.lyric_style;
        if style.is_kinetic() {
            use crate::lyrics_page::{LyricFont, specimen};
            let chosen = self.lyric_fonts.get(style);
            let mut face = group(p, IconKind::Lyrics, "主题字体").child(note(
                p,
                format!("{}  ·  {}，仅用于这个主题", style.name_zh(), chosen.label()),
            ));
            let mut sample = div()
                .w_full()
                .rounded(px(14.))
                .py(px(11.))
                .flex()
                .flex_col()
                .gap(px(2.))
                .items_center()
                .overflow_hidden()
                .bg(color_alpha(p.accent, if p.is_dark() { 28 } else { 17 }));
            for (line, size, color) in [
                ("沿着海风，写一封信", 25., p.text),
                ("風のゆくえ", 17., p.accent),
                ("A letter on the tide", 20., p.text),
                ("바람의 편지", 16., p.text_muted),
            ] {
                sample = sample.child(
                    div()
                        .max_w_full()
                        .truncate()
                        .font(specimen(window, style, chosen, line))
                        .text_size(px(size))
                        .line_height(px(size + 6.))
                        .text_color(rgb(color))
                        .child(line),
                );
            }
            face = face.child(sample);
            let choices = LyricFont::PICKS.map(|choice| {
                Chip::new(
                    choice.label(),
                    choice == chosen,
                    cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.lyric_fonts.set(style, choice);
                        this.save_settings();
                        cx.notify();
                    }),
                )
            });
            face = face.child(
                ChipGroup::new(
                    "prefs:theme-font".into(),
                    "当前主题的歌词字体",
                    Vec::from(choices),
                )
                .selection(ChipSelection::Single)
                .compact(true)
                .into_element(p, m),
            );
            right = right.child(face);
        }
        pair(
            width,
            scenes,
            right.child(matching).child(display).child(desktop),
        )
    }

    fn library_preferences(
        &mut self,
        width: f32,
        p: ControlPalette,
        m: ControlMetrics,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let pick = Button::new("prefs:pick".into(), "选择文件夹")
            .leading_icon(IconSource::builtin(IconKind::FolderPlus), 14.)
            .variant(ButtonVariant::Secondary)
            .pill()
            .focus(&self.focus.get("hub.tool.pick", cx))
            .on_click(cx.listener(|s, _, w, cx| s.pick_library_folder(w, cx)))
            .into_element(p, m);
        let rescan = Button::new(
            "prefs:rescan".into(),
            if self.scan_rx.is_some() {
                "正在扫描"
            } else {
                "重新扫描"
            },
        )
        .leading_icon(IconSource::builtin(IconKind::Refresh), 14.)
        .variant(ButtonVariant::Ghost)
        .pill()
        .disabled(self.scan_rx.is_some())
        .focus(&self.focus.get("hub.tool.rescan", cx))
        .on_click(cx.listener(|s, _, _, cx| s.rescan_library(cx)))
        .into_element(p, m);
        let manage = Button::new("prefs:manage".into(), "曲库管理与体检")
            .leading_icon(IconSource::builtin(IconKind::Sliders), 14.)
            .variant(ButtonVariant::Tinted)
            .pill()
            .focus(&self.focus.get("hub.tool.manage", cx))
            .on_click(cx.listener(|s, _, _, cx| {
                s.open_library_tools(crate::library_mgr::LibraryToolsTab::Folders, cx)
            }))
            .into_element(p, m);
        let mut figures = div().w_full().flex().gap(px(7.));
        for (label, value) in [
            ("歌曲", self.tracks.len()),
            ("专辑", self.album_shelf.len()),
            (
                "Hi-Res",
                self.tracks.iter().filter(|t| t.is_hires()).count(),
            ),
            (
                "DSD",
                self.tracks
                    .iter()
                    .filter(|t| t.spec.codec.starts_with("DSD"))
                    .count(),
            ),
        ] {
            figures = figures.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .bg(rgba(p.elevation().well_bg))
                    .rounded(px(12.))
                    .p(px(9.))
                    .child(
                        div()
                            .text_size(px(19.))
                            .text_color(rgb(p.text))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(value.to_string()),
                    )
                    .child(note(p, label)),
            );
        }
        let library = group(p, IconKind::Folder, "本地曲库")
            .child(figures)
            .child(note(
                p,
                format!(
                    "{} 个目录 · {}",
                    self.library_dirs.len(),
                    self.library_dir.display()
                ),
            ))
            .child(actions().child(pick).child(rescan).child(manage))
            .child(note(
                p,
                "FLAC · WAV · DSF / DFF · CUE · ALAC · MP3 · AAC · Opus · NCM",
            ));
        let ready = self.sonic.indices().len();
        let paused = self.sonic.paused();
        let pending = self.sonic.pending();
        let failed = self.sonic.failed();
        let status = if paused {
            "已暂停".to_owned()
        } else if pending > 0 {
            format!("待处理 {pending} 首")
        } else if self.tracks.len() == ready {
            "已完成".to_owned()
        } else {
            "打开地图继续分析".to_owned()
        };
        let analysis = group(p, IconKind::WaveScan, "声音分析")
            .child(item(
                p,
                "已分析",
                note(p, format!("{ready} / {} 首", self.tracks.len())),
            ))
            .child(
                div()
                    .w_full()
                    .h(px(5.))
                    .rounded_full()
                    .bg(rgba(p.elevation().well_bg))
                    .child(
                        div()
                            .h_full()
                            .rounded_full()
                            .bg(rgb(p.accent))
                            .w(gpui::relative(
                                (ready as f32 / self.tracks.len().max(1) as f32).min(1.),
                            )),
                    ),
            )
            .child(note(
                p,
                if failed > 0 {
                    format!("{status} · {failed} 首分析失败")
                } else {
                    status
                },
            ))
            .child(
                actions()
                    .child(
                        Button::new("prefs:atlas".into(), "音乐地图")
                            .variant(ButtonVariant::Tinted)
                            .pill()
                            .on_click(cx.listener(|s, _, _, cx| s.open_atlas(cx)))
                            .into_element(p, m),
                    )
                    .when(paused || pending > 0, |d| {
                        d.child(
                            Button::new(
                                "prefs:pause".into(),
                                if paused {
                                    "恢复分析"
                                } else {
                                    "暂停分析"
                                },
                            )
                            .variant(ButtonVariant::Secondary)
                            .pill()
                            .on_click(
                                cx.listener(move |s, _, _, cx| s.set_analysis_paused(!paused, cx)),
                            )
                            .into_element(p, m),
                        )
                    }),
            );
        let account = group(p, IconKind::Disc, "在线音乐").child(item(
            p,
            self.sources.name(),
            Button::new("prefs:login".into(), "管理音乐源")
                .variant(ButtonVariant::Secondary)
                .pill()
                .focus(&self.focus.get("hub.tool.login", cx))
                .on_click(cx.listener(|s, _, _, cx| {
                    s.settings_section = 5;
                    s.hub_settings_scroll.set_offset(Default::default());
                    cx.notify();
                }))
                .into_element(p, m),
        ));
        let choices = ONLINE_QUALITIES.map(|(quality, label)| {
            Chip::new(
                label,
                self.online_quality == quality,
                cx.listener(move |s, _: &ClickEvent, _, cx| {
                    s.online_quality = quality;
                    s.save_settings();
                    cx.notify();
                }),
            )
        });
        let account = account.child(note(p, "在线音质")).child(
            ChipGroup::new("prefs:quality".into(), "在线音质", Vec::from(choices))
                .selection(ChipSelection::Single)
                .compact(true)
                .into_element(p, m),
        );
        let history = group(p, IconKind::Queue, "听歌历史")
            .child(item(
                p,
                "记录播放历史",
                PillSwitch::new(
                    "prefs:history".into(),
                    !self.history_paused(),
                    &self.focus.get("prefs.history", cx),
                )
                .label("记录播放历史")
                .reduced_motion(self.reduced)
                .on_toggle(|s: &mut Self, on, _, cx| {
                    if s.history_paused() == on {
                        s.toggle_history(cx);
                    }
                })
                .into_element(p, m, cx),
            ))
            .child(note(
                p,
                "本地和在线歌曲的播放记录保存在本机。暂停后保留已有历史。",
            ));
        pair(
            width,
            column().child(library).child(history),
            column().child(analysis).child(account),
        )
    }
}

use super::*;

// Roving focus follows the active profile, including wrapped rows in a
// compact window. Do not reinterpret the player's other shortcuts.
fn profile_key(index: usize, count: usize, key: &str) -> Option<usize> {
    if count == 0 || index >= count {
        return None;
    }
    match key {
        "left" | "up" => Some((index + count - 1) % count),
        "right" | "down" => Some((index + 1) % count),
        "home" => Some(0),
        "end" => Some(count - 1),
        "enter" | "space" => Some(index),
        _ => None,
    }
}

impl AppState {
    fn show_profile_section(&mut self, section: usize, cx: &mut Context<Self>) {
        self.profile_name_input = None;
        self.settings_section = section;
        self.hub_settings_scroll.set_offset(Default::default());
        cx.notify();
    }

    pub(crate) fn show_device_profiles(&mut self, cx: &mut Context<Self>) {
        self.reveal_device_profiles = true;
        self.show_profile_section(0, cx);
    }

    pub(super) fn device_tuning_header(
        &self,
        p: ControlPalette,
        m: ControlMetrics,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        div()
            .w_full()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(
                note(
                    p,
                    format!("调音自动保存到「{}」", self.active_device_profile()),
                )
                .min_w_0()
                .flex_1()
                .truncate(),
            )
            .child(
                Button::new("prefs:go-output".into(), "设备档案")
                    .variant(ButtonVariant::Tinted)
                    .pill()
                    .focus(&self.focus.get("prefs.go-output", cx))
                    .on_click(cx.listener(|s, _, _, cx| s.show_device_profiles(cx)))
                    .into_element(p, m)
                    .py(px(5.))
                    .text_size(px(12.)),
            )
    }

    pub(super) fn device_profile_controls(
        &mut self,
        width: f32,
        p: ControlPalette,
        m: ControlMetrics,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let (selected, names) = self.device_profile_names();
        let count = names.len();
        let mut choices = actions()
            .id("prefs:profile-group")
            .w_full()
            .role(gpui::Role::RadioGroup)
            .aria_label("设备档案");
        for (index, name) in names.into_iter().enumerate() {
            let active = index == selected;
            let mut button =
                Button::new(ElementId::named_usize("prefs:device-profile", index), name)
                    .variant(if active {
                        ButtonVariant::Primary
                    } else {
                        ButtonVariant::Secondary
                    })
                    .pill()
                    .focus(&self.focus.get(&format!("prefs.device-profile.{index}"), cx))
                    .on_click(cx.listener(move |s, _, _, cx| s.select_device_profile(index, cx)));
            if active {
                button = button.leading_icon(IconSource::builtin(IconKind::Check), 12.);
            }
            choices = choices.child(
                button
                    .into_element(p, m)
                    .role(gpui::Role::RadioButton)
                    .aria_toggled(if active {
                        gpui::Toggled::True
                    } else {
                        gpui::Toggled::False
                    })
                    .tab_stop(active)
                    .on_key_down(cx.listener(move |s, ev: &KeyDownEvent, w, cx| {
                        let key = &ev.keystroke;
                        if key.modifiers.control || key.modifiers.alt || key.modifiers.platform {
                            return;
                        }
                        if let Some(next) = profile_key(index, count, &key.key) {
                            cx.stop_propagation();
                            if ev.is_held {
                                return;
                            }
                            s.select_device_profile(next, cx);
                            s.focus
                                .get(&format!("prefs.device-profile.{next}"), cx)
                                .focus(w, cx);
                        }
                    }))
                    .px(px(10.))
                    .py(px(5.))
                    .text_size(px(12.)),
            );
        }
        let tuning = if self.dsp.peq_enabled {
            self.dsp.peq_preset_name.as_str()
        } else {
            "直通"
        };
        let mut summary = actions().gap(px(12.));
        for (label, value) in [
            ("EQ", tuning),
            ("交叉馈送", self.dsp.crossfeed.label_zh()),
            ("响度均衡", self.dsp.replay_gain.label_zh()),
        ] {
            summary = summary.child(
                div()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .child(note(p, label).flex_none())
                    .child(
                        div()
                            .truncate()
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(p.text))
                            .child(value.to_owned()),
                    ),
            );
        }
        let mut panel = group(p, IconKind::Sliders, "设备档案")
            .child(choices)
            .child(summary)
            .child(div().w_full().h(px(1.)).bg(rgba(p.elevation().hairline)));
        if let Some(input) = self.profile_name_input.clone() {
            let field_width = if width >= 790. {
                (width - 12.) / 2.
            } else {
                width
            };
            input.update(cx, |field, cx| {
                field.set_width((field_width - 50.).clamp(90., 320.), cx);
                field.set_palette(p, cx);
            });
            panel = panel
                .child(div().child(input).on_key_down(cx.listener(
                    |s, ev: &KeyDownEvent, w, cx| {
                        // Keep typing (including Space and arrows) out of the player shortcuts.
                        cx.stop_propagation();
                        if ev.is_held {
                            return;
                        }
                        match ev.keystroke.key.as_str() {
                            "enter" => s.finish_profile_name(true, w, cx),
                            "escape" => s.finish_profile_name(false, w, cx),
                            _ => {}
                        }
                    },
                )))
                .child(note(p, "最多 12 个字，留空恢复原名。回车保存，Esc 取消。"))
                .child(
                    actions()
                        .child(
                            Button::new("prefs:profile-save".into(), "保存")
                                .variant(ButtonVariant::Primary)
                                .pill()
                                .focus(&self.focus.get("prefs.profile-save", cx))
                                .on_click(
                                    cx.listener(|s, _, w, cx| s.finish_profile_name(true, w, cx)),
                                )
                                .into_element(p, m),
                        )
                        .child(
                            Button::new("prefs:profile-cancel".into(), "取消")
                                .variant(ButtonVariant::Ghost)
                                .pill()
                                .focus(&self.focus.get("prefs.profile-cancel", cx))
                                .on_click(
                                    cx.listener(|s, _, w, cx| s.finish_profile_name(false, w, cx)),
                                )
                                .into_element(p, m),
                        ),
                );
        } else {
            let tuning = Button::new("prefs:go-dsp".into(), "调校声音")
                .variant(ButtonVariant::Tinted)
                .pill()
                .focus(&self.focus.get("prefs.go-dsp", cx))
                .on_click(cx.listener(|s, _, _, cx| s.show_profile_section(1, cx)))
                .into_element(p, m);
            let edit = Button::new("prefs:profile-edit".into(), "重命名")
                .variant(ButtonVariant::Ghost)
                .pill()
                .focus(&self.focus.get("prefs.profile-edit", cx))
                .on_click(cx.listener(|s, _, w, cx| s.begin_profile_name(w, cx)))
                .into_element(p, m);
            let hint = if self.audio_output.device_id.is_none() {
                "跟随系统默认时共用这组档案。选定设备后可分别保存调音和输出模式。"
            } else {
                "同一台 DAC 换耳机时，手动切换档案即可恢复调音和输出模式。播放器音量保持不变。"
            };
            panel = panel
                .child(actions().child(tuning).child(edit))
                .child(note(p, hint));
        }
        panel
    }

    fn begin_profile_name(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let label = self.active_device_profile();
        let p = self.palette();
        let input = cx.new(|cx| {
            let mut field = forma_ui::TextInput::new("prefs:profile-name".into(), "档案名", p, cx);
            field.set_value(label, cx);
            field
        });
        input.read(cx).focus_handle().focus(w, cx);
        self.profile_name_input = Some(input);
        cx.notify();
    }

    fn finish_profile_name(&mut self, save: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(input) = self.profile_name_input.as_ref() else {
            return;
        };
        if input.read(cx).is_composing() {
            return;
        }
        if save {
            let name = input.read(cx).value().to_owned();
            self.rename_device_profile(&name, cx);
            if self.profile_name_input.is_none() {
                self.show_toast(
                    format!("已保存档案「{}」", self.active_device_profile()),
                    self.palette().accent,
                    cx,
                );
            }
        } else {
            self.profile_name_input = None;
            cx.notify();
        }
        if self.profile_name_input.is_none() {
            self.focus.get("prefs.profile-edit", cx).focus(w, cx);
        }
    }
}

#[test]
fn device_profile_arrows_wrap_but_other_shortcuts_pass_through() {
    assert_eq!(profile_key(0, 5, "left"), Some(4));
    assert_eq!(profile_key(4, 5, "down"), Some(0));
    assert_eq!(profile_key(2, 5, "home"), Some(0));
    assert_eq!(profile_key(2, 5, "end"), Some(4));
    assert_eq!(profile_key(2, 5, "escape"), None);
    assert_eq!(profile_key(0, 0, "right"), None);
}

use super::*;

fn profile_columns(available: f32, widest: f32) -> usize {
    // Leave room for the focus border and both ends of the printed legend.
    // A 3+2 group is easier to scan than four names and a single orphan.
    let pitch = (widest + 16.).max(76.);
    [5, 3, 2].into_iter().find(|n| available >= *n as f32 * pitch).unwrap_or(1)
}

fn profile_choices(count: usize, selected: usize, columns: usize) -> ChoiceGrid {
    if count <= columns {
        // On one line, both arrow pairs still move by a single item.
        ChoiceGrid::new("prefs.device-profile", count, 1, selected)
    } else {
        ChoiceGrid::new("prefs.device-profile", count, columns, selected).centered_rows()
    }
}

impl AppState {
    fn profile_display_name(&self) -> &str {
        let (selected, names) = self.device_profile_names();
        names[selected]
    }

    pub(crate) fn show_device_profiles(&mut self, cx: &mut Context<Self>) {
        self.pick_preference(0, cx);
        self.reveal_device_profiles = true;
        cx.notify();
    }

    pub(super) fn device_tuning_header(
        &self,
        p: ControlPalette,
        m: ControlMetrics,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        div()
            .w_full()
            .px(px(16.))
            .flex()
            .items_center()
            .gap(px(8.))
            .child(
                note(
                    p,
                    crate::ui_format!(
                        "调音自动保存到「{}」",
                        "Tuning saves to “{}”",
                        self.profile_display_name()
                    ),
                )
                .min_w_0()
                .flex_1()
                .truncate(),
            )
            .child(
                Button::new("prefs:go-output".into(), tr("设备档案", "Device profiles"))
                    .variant(ButtonVariant::Ghost)
                    .trailing_icon(IconSource::builtin(IconKind::ChevronRight))
                    .focus(&self.focus.get("prefs.go-output", cx))
                    .on_click(cx.listener(|s, _, w, cx| {
                        s.show_device_profiles(cx);
                        let selected = s.device_profile_names().0;
                        s.focus.get(format!("prefs.device-profile.{selected}"), cx).focus(w, cx);
                    }))
                    .into_animated_element(p, m, self.reduced)
                    .py(px(5.))
                    .text_size(px(12.)),
            )
    }

    pub(super) fn device_profile_controls(
        &mut self,
        width: f32,
        p: ControlPalette,
        m: ControlMetrics,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let (selected, names) = self.device_profile_names();
        let widest = key_legend_width(window, names);
        let columns = profile_columns(width - 2. * (GROUP_INSET + 1.), widest);
        let grid = profile_choices(names.len(), selected, columns);
        let mut keys = forma_ui::KeyMatrix::new(columns, 34.)
            .centered_rows()
            .reduced_motion(self.reduced);
        for (index, name) in names.into_iter().enumerate() {
            let cell = grid.cell(
                self,
                index,
                ElementId::named_usize("prefs:device-profile", index),
                name,
                cx,
                |s, next, cx| s.select_device_profile(next, cx),
            );
            keys = keys.key(cell, index == selected, name.to_owned());
        }
        let choices = keys
            .into_element_with_rows(p, |line, row| {
                self.pref_row(&format!("profiles-{line}"), cx).child(row)
            })
            .id("prefs:profile-group")
            .role(gpui::Role::RadioGroup)
            .aria_label(tr("设备档案", "Device profiles"))
            .p(px(1.));
        let tuning = if self.dsp.peq_enabled {
            preset_label(self.dsp.peq_preset_name.as_str())
        } else {
            tr("直通", "Bypass")
        };
        let mut summary = actions().gap(px(12.));
        for (label, value) in [
            ("EQ", tuning),
            (
                tr("交叉馈送", "Crossfeed"),
                tr(
                    self.dsp.crossfeed.label_zh(),
                    match self.dsp.crossfeed {
                        forma_audio::CrossfeedMode::Off => "Off",
                        forma_audio::CrossfeedMode::Default => "Default",
                        forma_audio::CrossfeedMode::CMoy => "C.Moy",
                        forma_audio::CrossfeedMode::JanMeier => "Meier",
                    },
                ),
            ),
            (
                tr("响度均衡", "ReplayGain"),
                tr(
                    self.dsp.replay_gain.label_zh(),
                    match self.dsp.replay_gain {
                        forma_audio::ReplayGainMode::Off => "Off",
                        forma_audio::ReplayGainMode::Track => "Track",
                        forma_audio::ReplayGainMode::Album => "Album",
                    },
                ),
            ),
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
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(p.text))
                            .child(value.to_owned()),
                    ),
            );
        }
        let mut panel = group(p, IconKind::Sliders, tr("设备档案", "Device profiles"))
            .child(choices)
            .child(summary);
        if let Some(input) = self.profile_name_input.clone() {
            input.update(cx, |field, cx| {
                field.set_width((width - 50.).clamp(90., 320.), cx);
                field.set_palette(p, cx);
                field.set_surface(self.surfaces.get(SurfaceTarget::Settings), self.reduced, cx);
                field.set_placeholder(tr("档案名", "Profile name"), cx);
            });
            panel = panel
                .child(self.pref_row("profile-name", cx).child(input).on_key_down(cx.listener(
                    |s, ev: &KeyDownEvent, w, cx| {
                        if !matches!(ev.keystroke.key.as_str(), "backspace" | "escape" | "enter") {
                            return;
                        }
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
                .child(note(
                    p,
                    tr(
                        "最多 12 个字，留空恢复原名。回车保存，Esc 取消。",
                        "Up to 12 characters. Leave blank to reset. Enter saves, Esc cancels.",
                    ),
                ))
                .child(self.pref_row("profile-save", cx).child(
                    actions()
                        .child(
                            Button::new("prefs:profile-save".into(), tr("保存", "Save"))
                                .variant(ButtonVariant::Primary)
                                .focus(&self.focus.get("prefs.profile-save", cx))
                                .on_click(
                                    cx.listener(|s, _, w, cx| s.finish_profile_name(true, w, cx)),
                                )
                                .into_animated_element(p, m, self.reduced),
                        )
                        .child(
                            Button::new("prefs:profile-cancel".into(), tr("取消", "Cancel"))
                                .variant(ButtonVariant::Ghost)
                                .focus(&self.focus.get("prefs.profile-cancel", cx))
                                .on_click(
                                    cx.listener(|s, _, w, cx| s.finish_profile_name(false, w, cx)),
                                )
                                .into_animated_element(p, m, self.reduced),
                        ),
                ));
        } else {
            let tuning = Button::new("prefs:go-dsp".into(), tr("调校声音", "Tune audio"))
                .variant(ButtonVariant::Tinted)
                .leading_icon(IconSource::builtin(IconKind::Sliders), 14.)
                .focus(&self.focus.get("prefs.go-dsp", cx))
                .on_click(cx.listener(|s, _, w, cx| s.open_preference(1, w, cx)))
                .into_animated_element(p, m, self.reduced);
            let edit = Button::new("prefs:profile-edit".into(), tr("重命名", "Rename"))
                .variant(ButtonVariant::Ghost)
                .focus(&self.focus.get("prefs.profile-edit", cx))
                .on_click(cx.listener(|s, _, w, cx| s.begin_profile_name(w, cx)))
                .into_animated_element(p, m, self.reduced);
            let hint = if self.audio_output.device_id.is_none() {
                tr(
                    "跟随系统默认时共用这组档案。选定设备后可分别保存调音和输出模式。",
                    "System default uses shared profiles. Select a device to save its tuning and output mode separately.",
                )
            } else {
                tr(
                    "同一台 DAC 换耳机时，手动切换档案即可恢复调音和输出模式。播放器音量保持不变。",
                    "Switching headphones on one DAC? Select a profile to recall tuning and output mode. Volume stays the same.",
                )
            };
            panel = panel
                .child(self.pref_row("profile-edit", cx).child(actions().child(tuning).child(edit)))
                .child(note(p, hint));
        }
        panel
    }

    fn begin_profile_name(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let label = self.profile_display_name();
        let p = self.palette();
        let input = cx.new(|cx| {
            let mut field = forma_ui::TextInput::new(
                "prefs:profile-name".into(),
                tr("档案名", "Profile name"),
                p,
                cx,
            );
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
            // Confirming the localized factory title must not turn it into a
            // custom, persisted English label.
            if name == self.profile_display_name() {
                self.profile_name_input = None;
                cx.notify();
            } else {
                self.rename_device_profile(&name, cx);
            }
            if self.profile_name_input.is_none() {
                self.show_toast(
                    crate::ui_format!(
                        "已保存档案「{}」",
                        "Saved profile “{}”",
                        self.profile_display_name()
                    ),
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
    let profiles = profile_choices(5, 2, 5);
    assert_eq!(profiles.tab_stop, 2);
    assert_eq!(profiles.next(0, "left"), Some(4));
    assert_eq!(profiles.next(4, "down"), Some(0));
    assert_eq!(profiles.next(0, "up"), Some(4));
    assert_eq!(profiles.next(2, "home"), Some(0));
    assert_eq!(profiles.next(2, "end"), Some(4));
    assert_eq!(profiles.next(2, "enter"), Some(2));
    assert_eq!(profiles.next(2, "space"), Some(2));
    assert_eq!(profiles.next(2, "escape"), None);
    assert_eq!(profile_choices(0, 0, 1).next(0, "right"), None);
}

#[test]
fn device_profile_keys_reflow_without_hiding_a_custom_name() {
    assert_eq!(profile_columns(600., 90.), 5);
    assert_eq!(profile_columns(500., 90.), 3);
    assert_eq!(profile_columns(480., 160.), 2);
    assert_eq!(profile_columns(230., 160.), 1);
    let keys = profile_choices(5, 4, 3);
    assert_eq!(keys.next(4, "up"), Some(2));
    assert_eq!(keys.next(2, "down"), Some(4));
}

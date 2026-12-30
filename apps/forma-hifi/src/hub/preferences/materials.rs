use super::*;
use crate::surface_preferences::{GlassControl, MATERIALS};
use forma_ui::SurfaceMaterial;

const GAP: f32 = 6.;
const RADIUS: f32 = 10.;
const CHECK: f32 = 13.;
const CHECK_GAP: f32 = 2.;
const CELL_PADDING: f32 = 2.;
const INLINE_GAP: f32 = 12.;
const CAPTION_HEIGHT: f32 = 18.;
const CAPTION_GAP: f32 = 6.;
const ROW_GAP: f32 = 10.;

fn target_columns(available: f32, widest: f32) -> usize {
    // Reserve the focus border, four pixels of padding at either side,
    // and a little tolerance for fractional device scaling.
    let fit = widest + 12.;
    if available >= 3. * fit.max(86.) {
        3
    } else if available >= 2. * fit {
        2
    } else {
        1
    }
}

struct SampleLayout {
    columns: usize,
    width: f32,
    height: f32,
    inline_width: Option<f32>,
    caption_inset: f32,
}

impl SampleLayout {
    fn new(available: f32, caption: f32) -> Self {
        // Always reserve the full check. A three-column row can borrow
        // half of its matching blank inset before falling back to a list.
        let mark = CHECK + CHECK_GAP;
        let required = caption + 2. * (1. + CELL_PADDING) + mark;
        let columns = [MATERIALS.len(), 3]
            .into_iter()
            .find(|&n| {
                let inset = if n == 3 { mark * 0.5 } else { mark };
                (required + inset).max(84.) * n as f32 + GAP * (n - 1) as f32 <= available
            })
            .unwrap_or(1);
        let width = ((available - GAP * (columns - 1) as f32) / columns as f32).max(1.);
        // A narrow settings card can leave less than a third of a row for
        // the preview. Keep a full caption, then stack it if needed.
        let remaining = width - required - INLINE_GAP;
        let inline_width =
            (columns == 1 && remaining >= 36.).then(|| remaining.min(width * 0.35).min(100.));
        let height = match columns {
            1 => 38.,
            3 => (width * 0.56).clamp(50., 82.),
            _ => (width * 0.78).clamp(64., 88.),
        };
        Self {
            columns,
            width,
            height,
            inline_width,
            caption_inset: (width - required).clamp(0., mark),
        }
    }

    fn fit_height(mut self, viewport: f32) -> Self {
        // Long captions need a 3 + 2 grid. Reserve both caption lines and
        // the document links so the entire grid can be compared at the
        // bottom of a short pane. The full caption stays clickable.
        if self.columns == 3 {
            let legend = CAPTION_HEIGHT + CAPTION_GAP + 2. * (CELL_PADDING + 1.);
            let footer = 9. + COLUMN_GAP + 32. + 16.;
            let budget = viewport - ROW_GAP - footer - 2. * legend;
            self.height = self.height.min((budget * 0.5).max(38.));
        }
        self
    }
}

impl AppState {
    pub(super) fn material_targets(
        &self,
        area_width: f32,
        viewport_height: f32,
        p: ControlPalette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        // Keep the retired dock finish in storage. Its slot must not
        // renumber any of the other element IDs or keyboard stops.
        let targets = || {
            SurfaceTarget::ALL
                .into_iter()
                .filter(|&t| t != SurfaceTarget::Dock)
        };
        let count = targets().count();
        let active = targets()
            .position(|t| t == self.settings_surface)
            .unwrap_or(count);
        let widest = key_legend_width(window, targets().map(|area| area.label()));
        let available = area_width - 2. * (GROUP_INSET + 1.);
        let columns = target_columns(available, widest);
        let grid = ChoiceGrid::new("prefs.target", count, columns, active);
        let height = if viewport_height < 380. { 32. } else { 35. };
        let mut keys = forma_ui::KeyMatrix::new(columns, height).reduced_motion(self.reduced);
        for (index, area) in targets().enumerate() {
            let control = grid.cell(
                self,
                index,
                ElementId::named_usize("prefs:target", area as usize),
                area.label(),
                cx,
                move |s, next, cx| {
                    if let Some(area) = targets().nth(next)
                        && s.settings_surface != area
                    {
                        for drag in &s.glass_drags {
                            drag.set(false);
                        }
                        s.settings_surface = area;
                        cx.notify();
                    }
                },
            );
            keys = keys.key(control, index == active, area.label());
        }
        keys.into_element_with_rows(p, |line, row| {
            self.pref_row(&format!("areas-{line}"), cx).child(row)
        })
        .id("prefs:surface-targets")
        .role(gpui::Role::RadioGroup)
        .aria_label(tr("分区材质", "Materials by area"))
        .p(px(1.))
    }

    pub(super) fn material_samples(
        &self,
        area_width: f32,
        viewport_height: f32,
        p: ControlPalette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let target = self.settings_surface;
        let selected = self.surfaces.get(target);
        let labels = MATERIALS.map(crate::i18n::material_name);
        let mut style = window.text_style();
        style.font_weight = FontWeight::MEDIUM;
        let widest = labels.iter().fold(0_f32, |width, &text| {
            let run = style.to_run(text.len());
            let line = window
                .text_system()
                .layout_line(text, px(12.), &[run], None);
            width.max(f32::from(line.width).ceil())
        });
        // Keep all swatches fixed as the selection moves between glass and
        // ceramic. Budget for the target keys, three faders and their actions.
        let reserved = 178. + 150.;
        let layout = SampleLayout::new(area_width - GROUP_INSET * 2., widest)
            .fit_height(viewport_height - reserved);
        let inline = layout.inline_width.is_some();
        let active = MATERIALS
            .iter()
            .position(|&mat| mat == selected)
            .unwrap_or(MATERIALS.len());
        let grid = ChoiceGrid::new("prefs.material", MATERIALS.len(), layout.columns, active)
            .centered_rows();
        let mut samples = column()
            .id("prefs:material-samples")
            .role(gpui::Role::RadioGroup)
            .aria_label(target.label())
            .w_full()
            .gap(px(if inline { 3. } else { ROW_GAP }));
        for (row_index, line) in MATERIALS.chunks(layout.columns).enumerate() {
            let mut row = div().w_full().flex().justify_center().gap(px(GAP));
            for (column, &mat) in line.iter().enumerate() {
                let index = row_index * layout.columns + column;
                let chosen = mat == selected;
                let id = format!("prefs:material:{}", mat.id());
                let mut preview = self.surfaces;
                preview.set(target, mat);
                let swatch = GlassSheet::new(
                    ElementId::Name(format!("{id}.sample").into()),
                    GlassTier::Card,
                )
                .material_config(preview.card(target, self.reduced, 0.))
                .reduced_motion(self.reduced)
                .radius(RADIUS)
                .backdrop(self.surface_backdrop(false));
                let surface = div()
                    .relative()
                    .flex_none()
                    .h(px(layout.height))
                    .when_some(layout.inline_width, |d, width| d.w(px(width)))
                    .when(!inline, |d| d.w_full());
                let caption = div()
                    .flex()
                    .min_w_0()
                    .items_center()
                    .gap(px(CHECK_GAP))
                    .when(inline, |d| d.flex_1())
                    .when(!inline, |d| d.pl(px(layout.caption_inset)))
                    .text_size(px(12.))
                    .line_height(px(CAPTION_HEIGHT))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(if chosen { p.text } else { p.glass_text_muted() }))
                    .child(div().min_w_0().child(labels[index]))
                    .child(choice_mark(
                        div()
                            .size(px(CHECK))
                            .flex_none()
                            .child(Icon::builtin(IconKind::Check, CHECK, p.accent).into_element()),
                        chosen,
                        self.reduced,
                    ));
                row = row.child(
                    grid.cell(
                        self,
                        index,
                        id.into(),
                        labels[index],
                        cx,
                        move |s, next, cx| {
                            let mat = MATERIALS[next];
                            if s.surfaces.get(target) != mat {
                                s.surfaces.set(target, mat);
                                s.save_settings();
                                cx.notify();
                            }
                        },
                    )
                    .flex_none()
                    .w(px(layout.width))
                    .rounded(px(RADIUS + CELL_PADDING + 1.))
                    .p(px(CELL_PADDING))
                    .when(!inline, |d| d.flex_col())
                    .gap(px(if inline { INLINE_GAP } else { CAPTION_GAP }))
                    .sample_feedback(p, chosen, self.reduced, surface, swatch)
                    .child(caption),
                );
            }
            samples = samples.child(
                self.pref_row(&format!("samples-{row_index}"), cx)
                    .child(row),
            );
        }
        samples
    }

    pub(super) fn material_controls(
        &self,
        width: f32,
        p: ControlPalette,
        m: ControlMetrics,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        use GlassControl::*;
        let target = self.settings_surface;
        if self.surfaces.get(target) == SurfaceMaterial::CeramicMatte {
            return note(p, tr("陶瓷哑光为实色。选择玻璃材质可调节透光。", "Choose a glass finish to adjust transparency."))
                .into_any_element();
        }
        let controls: &[GlassControl] = match target {
            SurfaceTarget::Canvas => &[Opacity],
            SurfaceTarget::Mini => &[Opacity, Highlights],
            _ => &[Opacity, Highlights, Refraction],
        };
        let name = |control| match control {
            Opacity => tr("不透明度", "Opacity"),
            Highlights if target == SurfaceTarget::Mini => tr("光感", "Light"),
            Highlights => tr("边缘高光", "Edge highlights"),
            Refraction => tr("折射强度", "Refraction"),
        };
        let available = width - 2. * GROUP_INSET;
        let label_w = key_legend_width(window, controls.iter().copied().map(name)).ceil() + 4.;
        let stacked = available < label_w + 150.;
        let mut body = column().w_full().gap(px(1.));
        for &control in controls {
            let value = self.surfaces.level(target, control);
            let maximum = if target == SurfaceTarget::Mini && control == Highlights {
                180
            } else {
                control.max()
            };
            let label = name(control);
            let id = format!("prefs.glass.{}", control.key());
            let handle = self.focus.get(&id, cx);
            let slider = TactileSlider::new(
                id.into(), value as f32, 0., maximum as f32,
                &handle, self.glass_drags[control as usize].clone(),
                move |s: &mut Self, v, _, cx| {
                    let next = v.round().clamp(0., maximum as f32) as u8;
                    if target == s.settings_surface && next != s.surfaces.level(target, control) {
                        s.surfaces.set_level(target, control, next);
                        s.save_settings();
                        cx.notify();
                    }
                },
            )
            .label(label)
            .tactile()
            .fill(true)
            .step(1.)
            .wheel_step(2.)
            .reduced_motion(self.reduced)
            .into_element(p, m, cx);
            let title = div().text_size(px(12.5)).text_color(rgb(p.text))
                .when(!stacked, |d| d.w(px(label_w)).flex_none())
                .child(label);
            let readout = div().text_size(px(12.)).font_family("Consolas").text_right()
                .text_color(rgb(p.glass_text_muted())).w(px(40.)).flex_none()
                .child(format!("{value}%"));
            let row = div().flex().w_full().min_w_0().items_center().gap(px(9.));
            let row = if stacked {
                column().w_full().child(row.justify_between().child(title).child(readout)).child(slider)
            } else {
                row.child(title).child(div().min_w_0().flex_1().child(slider)).child(readout)
            };
            body = body.child(self.pref_row(control.key(), cx).child(row));
        }
        let tuned = self.surfaces.is_tuned(target);
        let reset = Button::new("prefs:glass-reset".into(), tr("还原参数", "Reset values"))
            .variant(ButtonVariant::Ghost)
            .disabled(!tuned)
            .on_click(cx.listener(move |s, _, _, cx| {
                s.surfaces.reset_levels(target);
                s.save_settings();
                cx.notify();
            }))
            .into_animated_element(p, m, self.reduced)
            .text_size(px(12.)).px(px(5.)).py(px(4.));
        let mut tools = actions().w_full().justify_between().child(reset);
        if SurfaceTarget::CARDS.contains(&target) {
            let mut preview = self.surfaces;
            let can_sync = preview.match_cards(target);
            let sync = Button::new("prefs:glass-match".into(), tr("同步至其他玻璃卡片", "Copy to other glass cards"))
                .variant(ButtonVariant::Ghost)
                .disabled(!can_sync)
                .on_click(cx.listener(move |s, _, _, cx| {
                    if s.surfaces.match_cards(target) {
                        s.save_settings();
                        s.show_toast(tr("已同步玻璃参数", "Glass values copied"), s.palette().accent, cx);
                        cx.notify();
                    }
                }))
                .into_animated_element(p, m, self.reduced)
                .text_size(px(12.)).px(px(5.)).py(px(4.));
            tools = tools.child(sync);
        }
        if controls.contains(&Refraction) && self.surface_backdrop(false).is_none() {
            body = body.child(note(p, tr("折射仅在样片和应用内背景上可见。", "Refraction is visible on samples and in-app backgrounds.")));
        }
        body.child(self.pref_row("glass-actions", cx).child(tools)).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_keys_fit_the_widest_legend_and_focus_border() {
        assert_eq!(target_columns(396., 91.), 3);
        assert_eq!(target_columns(258., 52.), 3);
        assert_eq!(target_columns(258., 91.), 2);
        assert_eq!(target_columns(198., 91.), 1);
    }

    #[gpui::test]
    fn glass_sliders_update_only_the_active_target(cx: &mut gpui::TestAppContext) {
        struct Sliders(gpui::Entity<AppState>);
        impl gpui::Render for Sliders {
            fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                self.0.update(cx, |s, cx| {
                    div().size_full().px(px(GROUP_INSET))
                        .child(s.material_controls(430., s.palette(), s.metrics(), w, cx))
                })
            }
        }

        let root = tempfile::tempdir().unwrap();
        let state = cx.new(|cx| AppState::new(cx, root.path().to_owned()));
        let area = SurfaceTarget::Library;
        state.update(cx, |s, cx| {
            s.pick_preference(2, cx);
            s.reduced = true;
            s.settings_surface = area;
            s.surfaces.set(area, SurfaceMaterial::PrismLiquid);
        });
        let win = cx.open_window(gpui::size(px(430.), px(280.)), |_, _| Sliders(state.clone()));
        cx.run_until_parked();
        use GlassControl::*;
        for (control, key, level) in [
            (Opacity, "home", 0), (Opacity, "right", 1),
            (Refraction, "end", 200), (Highlights, "left", 99),
        ] {
            let focus = state.update(cx, |s, cx| s.focus.get(format!("prefs.glass.{}", control.key()), cx));
            win.update(cx, |_, w, cx| focus.focus(w, cx)).unwrap();
            cx.simulate_keystrokes(win.into(), key);
            state.update(cx, |s, _| {
                assert_eq!(s.surfaces.level(area, control), level);
                assert!(!s.surfaces.is_tuned(SurfaceTarget::Settings));
            });
        }
    }

    #[gpui::test]
    fn workspace_settings_material_target_keys(cx: &mut gpui::TestAppContext) {
        struct Areas(gpui::Entity<AppState>);
        impl gpui::Render for Areas {
            fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                self.0.update(cx, |s, cx| {
                    div()
                        .size_full()
                        .px(px(GROUP_INSET))
                        .child(s.material_targets(430., 400., s.palette(), w, cx))
                })
            }
        }

        let dir = tempfile::tempdir().unwrap();
        let state = cx.new(|cx| AppState::new(cx, dir.path().to_owned()));
        let before = state.update(cx, |s, cx| {
            s.reduced = true;
            s.pick_preference(2, cx);
            s.settings_surface = SurfaceTarget::Queue;
            s.surfaces
        });
        let win = cx.open_window(gpui::size(px(430.), px(400.)), |_, _| Areas(state.clone()));
        cx.run_until_parked();
        let focus = state.update(cx, |s, cx| s.focus.get("prefs.target.0", cx));
        win.update(cx, |_, w, cx| focus.focus(w, cx)).unwrap();
        for (key, index, expected) in [
            ("down", 3, SurfaceTarget::Settings),
            ("down", 6, SurfaceTarget::Canvas),
            ("up", 3, SurfaceTarget::Settings),
            ("end", 8, SurfaceTarget::Navigation),
            ("space", 8, SurfaceTarget::Navigation),
            ("right", 0, SurfaceTarget::Queue),
            ("left", 8, SurfaceTarget::Navigation),
            ("home", 0, SurfaceTarget::Queue),
            ("enter", 0, SurfaceTarget::Queue),
        ] {
            cx.simulate_keystrokes(win.into(), key);
            win.update(cx, |_, w, cx| {
                state.update(cx, |s, cx| {
                    assert_eq!(s.settings_surface, expected);
                    assert!(
                        s.focus
                            .get(format!("prefs.target.{index}"), cx)
                            .is_focused(w)
                    );
                    for t in SurfaceTarget::ALL {
                        assert_eq!(s.surfaces.get(t), before.get(t));
                    }
                });
                w.refresh();
            })
            .unwrap();
            cx.run_until_parked();
        }
    }

    #[test]
    fn samples_keep_equal_widths_and_leave_space_for_the_check() {
        for (available, label_width, columns) in [
            (500., 48., 5),
            (398., 48., 3),
            (279., 48., 3),
            (388., 82., 3),
            (355., 82., 3),
            (260., 82., 1),
        ] {
            let layout = SampleLayout::new(available, label_width);
            assert_eq!(layout.columns, columns);
            let row = layout.width * columns as f32 + GAP * (columns - 1) as f32;
            assert!((row - available).abs() < 0.01);
            let required = label_width + 2. * (CELL_PADDING + 1.) + CHECK + CHECK_GAP;
            assert!(layout.width >= required + layout.caption_inset);
            assert!(layout.caption_inset >= (CHECK + CHECK_GAP) * 0.5);
            if layout.width >= required + CHECK + CHECK_GAP {
                assert_eq!(layout.caption_inset, CHECK + CHECK_GAP);
            }
            assert!(columns == 1 || MATERIALS.len() % columns != 1);
        }
        assert_eq!(SampleLayout::new(170., 90.).inline_width, Some(47.));
        assert_eq!(SampleLayout::new(130., 82.).inline_width, None);
    }

    #[test]
    fn compact_material_rows_keep_their_full_captions_above_the_footer() {
        let wide_labels = |viewport| SampleLayout::new(505., 82.).fit_height(viewport);
        let short = wide_labels(230.);
        assert_eq!(short.columns, 3);
        assert!(short.height >= 38. && short.height <= 46.);
        assert_eq!(wide_labels(110.).height, 38.);
        assert_eq!(wide_labels(465.).height, 82.);
        assert_eq!(short.width, wide_labels(465.).width);
        let single = SampleLayout::new(505., 48.);
        assert_eq!(single.columns, 5);
        let original = single.height;
        assert_eq!(single.fit_height(230.).height, original);
    }

    #[test]
    fn keyboard_follows_centered_samples_after_reflow() {
        let grid = |columns| {
            ChoiceGrid::new("prefs.material", MATERIALS.len(), columns, 4).centered_rows()
        };
        assert_eq!(grid(3).next(0, "down"), Some(3));
        assert_eq!(grid(3).next(2, "down"), Some(4));
        assert_eq!(grid(3).next(4, "up"), Some(2));
        assert_eq!(grid(3).next(3, "up"), Some(0));
        for columns in [1, 3, 5] {
            let grid = grid(columns);
            assert_eq!(grid.tab_stop, 4);
            assert_eq!(grid.next(4, "right"), Some(0));
            assert_eq!(grid.next(0, "end"), Some(4));
            for index in 0..MATERIALS.len() {
                for key in ["up", "down", "left", "right", "enter", "space"] {
                    let next = grid.next(index, key).unwrap();
                    assert!(next < MATERIALS.len());
                    if columns != MATERIALS.len() && matches!(key, "up" | "down") {
                        assert_ne!(next, index);
                    }
                }
            }
        }
    }

    #[gpui::test]
    fn workspace_settings_material_samples(cx: &mut gpui::TestAppContext) {
        struct Gallery(gpui::Entity<AppState>);
        impl gpui::Render for Gallery {
            fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                self.0.update(cx, |s, cx| {
                    div()
                        .size_full()
                        .px(px(GROUP_INSET))
                        .child(s.material_samples(430., 400., s.palette(), w, cx))
                })
            }
        }

        let dir = tempfile::tempdir().unwrap();
        let state = cx.new(|cx| AppState::new(cx, dir.path().to_owned()));
        let target = SurfaceTarget::Settings;
        let before = state.update(cx, |s, cx| {
            s.reduced = true;
            s.pick_preference(2, cx);
            s.settings_surface = target;
            s.surfaces.set(target, MATERIALS[4]);
            s.surfaces
        });
        let win = cx.open_window(gpui::size(px(430.), px(400.)), |_, _| {
            Gallery(state.clone())
        });
        cx.run_until_parked();
        let focus = state.update(cx, |s, cx| s.focus.get("prefs.material.4", cx));
        win.update(cx, |_, w, cx| focus.focus(w, cx)).unwrap();
        for (key, index) in [
            ("right", 0),
            ("left", 4),
            ("home", 0),
            ("right", 1),
            ("space", 1),
            ("end", 4),
            ("enter", 4),
        ] {
            cx.simulate_keystrokes(win.into(), key);
            win.update(cx, |_, w, cx| {
                state.update(cx, |s, cx| {
                    assert_eq!(s.surfaces.get(target), MATERIALS[index]);
                    assert!(
                        s.focus
                            .get(format!("prefs.material.{index}"), cx)
                            .is_focused(w)
                    );
                    for other in SurfaceTarget::ALL {
                        if other != target {
                            assert_eq!(s.surfaces.get(other), before.get(other));
                        }
                    }
                });
                w.refresh();
            })
            .unwrap();
            cx.run_until_parked();
        }
    }
}

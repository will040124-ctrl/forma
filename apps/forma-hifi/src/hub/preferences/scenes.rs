use super::*;
use forma_scene::{Quality, Surface};

const PAGE_SIZE: usize = 4;
const ROW_HEIGHT: f32 = 49.;
const ROW_GAP: f32 = 2.;

// Paging is view state, independent of the actual selected theme. Only keep
// a manual page while it still belongs to the same player and selection.
#[derive(Clone, Copy)]
struct ThemePages {
    owner: gpui::EntityId,
    pages: [Option<(usize, usize)>; 2],
}
impl gpui::Global for ThemePages {}

impl ThemePages {
    fn read(cx: &Context<AppState>) -> Self {
        let owner = cx.entity_id();
        cx.try_global::<Self>()
            .copied()
            .filter(|memo| memo.owner == owner)
            .unwrap_or(Self {
                owner,
                pages: [None; 2],
            })
    }

    fn page(self, glass: bool, selected: usize, count: usize) -> usize {
        self.pages[usize::from(glass)]
            .filter(|&(old, _)| old == selected)
            .map_or(selected / PAGE_SIZE, |(_, page)| page)
            .min(count.saturating_sub(1) / PAGE_SIZE)
    }
}

fn field_heading(p: ControlPalette, label: &'static str) -> gpui::Div {
    div()
        .min_w_0()
        .text_size(px(13.))
        .line_height(px(19.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(rgb(p.text))
        .child(label)
}

impl AppState {
    // The new entry is appended to its group. Page to it without changing
    // the active radio button, the lyric style or the playback surface.
    pub(crate) fn reveal_imported_theme(&self, glass: bool, cx: &mut Context<Self>) {
        let entries = self.scenes.entries.iter().filter(|e| e.theme.surface().glass() == glass);
        let active = entries.clone().position(|e| self.scenes.selected(glass, &e.id))
            .map_or(0, |index| index + 1);
        let mut memo = ThemePages::read(cx);
        memo.pages[usize::from(glass)] = Some((active, entries.count() / PAGE_SIZE));
        cx.set_global(memo);
    }

    pub(super) fn theme_engine_preferences(
        &self,
        width: f32,
        p: ControlPalette,
        m: ControlMetrics,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let inner = (width - 2. * GROUP_INSET).max(1.);
        let keys = ColumnKeys::new(inner, 0., window, p, m, self.reduced);
        let quality = self.scenes.prefs.quality;
        let labels = Quality::ALL.map(|option| match option {
            Quality::Auto => tr("自动", "Auto"),
            Quality::Eco => tr("节能", "Eco"),
            Quality::Balanced => tr("均衡", "Balanced"),
            Quality::High => tr("高画质", "High"),
        });
        let choices = Quality::ALL
            .into_iter()
            .zip(labels)
            .map(|(option, label)| {
                Chip::new(
                    label,
                    quality == option,
                    cx.listener(move |s, _, _, cx| {
                        if s.scenes.prefs.quality != option {
                            s.scenes.prefs.quality = option;
                            s.save_settings();
                            cx.notify();
                        }
                    }),
                )
            })
            .collect();
        let quality_label = tr("场景画质", "Scene quality");
        let render = column()
            .w_full()
            .gap(px(6.))
            .child(field_heading(p, quality_label))
            .child(keys.render("prefs:render-quality", quality_label, choices, labels))
            .child(note(
                p,
                match quality {
                    Quality::Auto => tr(
                        "根据显卡选择节能或均衡，歌词保持清晰。",
                        "Choose Eco or Balanced for this GPU while keeping lyrics sharp.",
                    ),
                    Quality::Eco => tr(
                        "降低材质和雨滴模拟精度，减少显卡负担。",
                        "Reduce texture and rain detail to lower GPU use.",
                    ),
                    Quality::Balanced => tr(
                        "兼顾墙面纹理、雨滴细节和能耗。",
                        "Balance wall texture and raindrop detail with power use.",
                    ),
                    Quality::High => tr(
                        "保留更多材质细节，提高雨窗刷新频率。",
                        "Use finer textures and refresh the rain more often.",
                    ),
                },
            ));
        let choices = crate::scene_engine::performance::Mode::ALL
            .into_iter()
            .map(|mode| {
                Chip::new(
                    mode.label(),
                    self.scenes.prefs.director == mode,
                    cx.listener(move |s, _, _, cx| {
                        if s.scenes.prefs.director != mode {
                            s.scenes.prefs.director = mode;
                            s.save_settings();
                            cx.notify();
                        }
                    }),
                )
            })
            .collect();
        let director_label = tr("场景导演", "Scene direction");
        let director = column()
            .w_full()
            .gap(px(6.))
            .child(field_heading(p, director_label))
            .child(keys.render(
                "prefs:director",
                director_label,
                choices,
                crate::scene_engine::performance::Mode::ALL.map(|mode| mode.label()),
            ))
            .child(note(
                p,
                self.scenes
                    .direction_label(self.stage_position().unwrap_or(0.)),
            ));

        let mut panel = group(p, IconKind::Sliders, tr("主题引擎", "Theme engine"))
            .child(pair(
                inner,
                self.pref_row("render", cx).child(render),
                self.pref_row("director", cx).child(director),
            ))
            .child(separator(p))
            .child(note(
                p,
                tr("墙面与雨窗各记住一个主题，应用于使用该场景的所有歌曲。", "Choose one theme for walls and spaces and another for rain. Each applies to all tracks using that scene."),
            ))
            .child(pair(
                inner,
                self.theme_choices(false, p, m, cx),
                self.theme_choices(true, p, m, cx),
            ));
        let import = Button::new(
            "prefs:theme-import".into(),
            tr("导入主题", "Import theme"),
        )
        .leading_icon(IconSource::builtin(IconKind::FolderPlus), 14.)
        .variant(ButtonVariant::Tinted)
        .disabled(self.scenes.busy())
        .focus(&self.focus.get("prefs.theme.import", cx))
        .on_click(cx.listener(|s, _, _, cx| s.import_theme(cx)))
        .into_animated_element(p, m, self.reduced);
        let open = Button::new(
            "prefs:theme-folder".into(),
            tr("打开主题目录", "Open themes folder"),
        )
        .leading_icon(IconSource::builtin(IconKind::Folder), 14.)
        .variant(ButtonVariant::Secondary)
        .focus(&self.focus.get("prefs.theme.folder", cx))
        .on_click(cx.listener(|s, _, _, cx| s.open_scenes(cx)))
        .into_animated_element(p, m, self.reduced);
        let refresh = Button::new(
            "prefs:theme-refresh".into(),
            if self.scenes.loading {
                tr("正在读取", "Loading")
            } else {
                tr("重新加载", "Reload")
            },
        )
        .leading_icon(IconSource::builtin(IconKind::Refresh), 14.)
        .variant(ButtonVariant::Ghost)
        .disabled(self.scenes.busy())
        .focus(&self.focus.get("prefs.theme.reload", cx))
        .on_click(cx.listener(|s, _, _, cx| s.reload_scenes(true, cx)))
        .into_animated_element(p, m, self.reduced);
        panel = panel.child(self.pref_row("themes", cx)
            .child(actions().child(import).child(open).child(refresh)));
        if let Some((message, failed)) = self.scenes.transfer_notice() {
            panel = panel.child(note(p, message).text_color(rgb(if failed { p.error } else { p.accent })));
        } else {
            panel = panel.child(note(p, tr(
                "导入最多 256 KiB 的 JSON 主题，选中后才会应用。安装目录的「主题制作」中有模板和说明。",
                "Import a JSON theme up to 256 KiB. Select it to apply it. See 主题制作 next to Forma for templates and a guide.",
            )));
        }
        for issue in &self.scenes.issues {
            panel = panel.child(note(p, issue.message()).text_color(rgb(p.error)));
        }
        panel
    }

    fn theme_choices(
        &self,
        glass: bool,
        p: ControlPalette,
        m: ControlMetrics,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        use crate::lyrics_page::LyricStyle;
        let (list_id, prefix, style, title, builtin, edit_title) = if glass {
            (
                "prefs:themelist:rain",
                "prefs.rain",
                LyricStyle::Nebbia,
                tr("雨窗主题", "Rain themes"),
                tr("内置 · 雨窗", "Built-in · Rain"),
                tr("编辑当前雨窗", "Edit rain theme"),
            )
        } else {
            (
                "prefs:themelist:wall",
                "prefs.wall",
                LyricStyle::Doom,
                tr("墙面与空间主题", "Wall and space themes"),
                tr("内置 · 墙面", "Built-in · Wall"),
                tr("编辑当前墙面或空间", "Edit wall or space"),
            )
        };
        // Keep ids from this render. A concurrent directory reload must
        // never turn a click on one theme into a different selection.
        let entries = self
            .scenes
            .entries
            .iter()
            .filter(|entry| entry.theme.surface().glass() == glass)
            .collect::<Vec<_>>();
        let ids = Rc::new(
            std::iter::once(String::new())
                .chain(entries.iter().map(|entry| entry.id.clone()))
                .collect::<Vec<_>>(),
        );
        let count = ids.len();
        let active = ids
            .iter()
            .position(|id| self.scenes.selected(glass, id))
            .unwrap_or(0);
        let page = ThemePages::read(cx).page(glass, active, count);
        let start = page * PAGE_SIZE;
        let end = (start + PAGE_SIZE).min(count);
        let paged = count > PAGE_SIZE;
        let grid = ChoiceGrid::new(prefix, count, 1, active).on_page(start..end);
        let generation = self.playback_generation;
        let current = if active == 0 {
            style.name_zh()
        } else {
            entries[active - 1].display_name()
        };
        let edit = Button::new(format!("prefs:studio:{glass}").into(), tr("编辑", "Edit"))
            .leading_icon(IconSource::builtin(IconKind::Sliders), 13.)
            .variant(ButtonVariant::Tinted)
            .disabled(self.scenes.busy())
            .focus(&self.focus.get(format!("{prefix}.edit"), cx))
            .on_click(cx.listener(move |s, _, w, cx| s.open_theme_studio(glass, w, cx)))
            .into_animated_element(p, m, self.reduced)
            .aria_label(edit_title)
            .flex_none()
            .px(px(10.))
            .py(px(5.))
            .text_size(px(12.));
        let export_title = if glass {
            tr("导出当前雨窗主题", "Export current rain theme")
        } else {
            tr("导出当前墙面或空间主题", "Export current wall or space theme")
        };
        let export = Button::new(format!("prefs:theme-export:{glass}").into(), tr("导出", "Export"))
            .leading_icon(IconSource::builtin(IconKind::External), 13.)
            .variant(ButtonVariant::Secondary)
            .disabled(self.scenes.busy())
            .focus(&self.focus.get(format!("{prefix}.export"), cx))
            .on_click(cx.listener(move |s, _, _, cx| s.export_theme(glass, cx)))
            .into_animated_element(p, m, self.reduced)
            .aria_label(export_title)
            .flex_none()
            .px(px(10.))
            .py(px(5.))
            .text_size(px(12.));
        let header = div()
            .w_full()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(9.))
            .min_h(px(36.))
            .child(
                div().flex().items_center().gap(px(9.))
                    .flex_1()
                    .min_w(px(170.))
                    .child(div().size(px(29.)).flex_none()
                        .child(crate::immersive::scene_sample(
                            style, true, p.text, p, forma_ui::ReliefMotion::default(),
                        )))
                    .child(column().flex_1().gap(px(1.))
                        .child(field_heading(p, title))
                        .child(note(p, current).truncate())),
            )
            .child(actions().child(edit).child(export));
        let mut rows = column()
            .id(list_id)
            .w_full()
            .gap(px(ROW_GAP))
            // Keep page controls under the pointer on a partial last page.
            .when(paged, |list| {
                list.min_h(px((ROW_HEIGHT + ROW_GAP) * PAGE_SIZE as f32 - ROW_GAP))
            })
            .role(gpui::Role::RadioGroup)
            .aria_label(title);
        for index in start..end {
            let (name, detail) = if index == 0 {
                (style.name_zh(), builtin.to_owned())
            } else {
                let entry = entries[index - 1];
                let surface = match entry.theme.surface() {
                    Surface::Wall => tr("墙面", "Wall"),
                    Surface::Space => tr("空间", "Space"),
                    Surface::Rain => tr("雨窗", "Rain"),
                };
                let source = entry.file_name().unwrap_or(tr("内置", "Built-in"));
                let shots = entry.theme.shots();
                let unit = tr("镜", if shots == 1 { "shot" } else { "shots" });
                (
                    entry.display_name(),
                    format!("{surface} · {shots} {unit} · {source}"),
                )
            };
            let selected = index == active;
            let keys = ids.clone();
            rows = rows.child(self.pref_row(&format!("{prefix}-{}", index - start), cx).child(
                grid.cell(
                    self,
                    index,
                    format!("prefs:theme:{glass}:{}", ids[index]).into(),
                    format!("{name} · {detail}"),
                    cx,
                    move |s, next, cx| {
                        if generation == s.playback_generation {
                            s.choose_theme(glass, &keys[next], cx);
                            if s.scenes.selected(glass, &keys[next]) {
                                // A keyboard jump can return to a previously
                                // active theme. Retire any old manual page.
                                let mut memo = ThemePages::read(cx);
                                if memo.pages[usize::from(glass)].take().is_some() {
                                    cx.set_global(memo);
                                }
                            }
                        }
                    },
                )
                .key_feedback(p, selected, self.reduced, 9.)
                .w_full()
                .min_h(px(ROW_HEIGHT))
                .gap(px(8.))
                .px(px(10.))
                .py(px(5.))
                .child(
                    column()
                        .flex_1()
                        .gap(px(1.))
                        .child(
                            div()
                                .truncate()
                                .text_size(px(13.))
                                .line_height(px(18.))
                                .font_weight(if selected { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                                .text_color(rgb(if selected { p.text } else { p.glass_text_muted() }))
                                .child(name.to_owned()),
                        )
                        .child(
                            note(p, detail)
                                .truncate()
                                .text_size(px(11.5))
                                .line_height(px(16.)),
                        ),
                )
                .child(choice_mark(
                    div().size(px(14.)).flex_none()
                        .child(Icon::builtin(IconKind::Check, 14., p.accent).into_element()),
                    selected,
                    self.reduced,
                )),
            ));
        }
        let mut section = column().w_full().gap(px(6.))
            .child(self.pref_row(prefix, cx).child(header))
            .child(rows);
        if paged {
            let mut pager = div()
                .w_full()
                .flex()
                .items_center()
                .gap(px(4.))
                .child(note(p, format!("{} – {end}  /  {count}", start + 1)).flex_1());
            for (back, label, icon) in [
                (true, tr("上一页", "Previous page"), IconKind::ChevronLeft),
                (false, tr("下一页", "Next page"), IconKind::ChevronRight),
            ] {
                let next = if back {
                    page.saturating_sub(1)
                } else {
                    page + 1
                };
                pager = pager.child(
                    Button::new(format!("{list_id}:page:{back}").into(), label)
                        .variant(ButtonVariant::Ghost)
                        .square(true)
                        .with_icon(IconSource::builtin(icon), 14.)
                        .disabled(if back { start == 0 } else { end == count })
                        .on_click(cx.listener(move |s, _, w, cx| {
                            let mut memo = ThemePages::read(cx);
                            memo.pages[usize::from(glass)] = Some((active, next));
                            cx.set_global(memo);
                            let slot = if active / PAGE_SIZE == next {
                                active
                            } else {
                                next * PAGE_SIZE
                            };
                            s.focus.get(format!("{prefix}.{slot}"), cx).focus(w, cx);
                            cx.notify();
                        }))
                        .into_animated_element(p, m, self.reduced)
                        .w(px(30.))
                        .h(px(30.)),
                );
            }
            section = section.child(self.pref_row(&format!("{prefix}-pages"), cx).child(pager));
        }
        section
    }
}

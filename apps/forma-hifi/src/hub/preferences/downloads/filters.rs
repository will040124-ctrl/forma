use super::*;
use crate::music_sources::CATALOG;
use forma_ui::SearchInput;
use gpui::Entity;

fn status_label(status: Status) -> &'static str {
    match status {
        Status::All => tr("全部", "All"),
        Status::Active => tr("下载中", "Active"),
        Status::Queued => tr("等待中", "Queued"),
        Status::Paused => tr("已暂停", "Paused"),
        Status::Failed => tr("失败", "Failed"),
        Status::Partial => tr("部分完成", "Partial"),
        Status::Complete => tr("已完成", "Complete"),
        Status::Cancelled => tr("已取消", "Canceled"),
    }
}

impl AppState {
    pub(in crate::hub) fn reset_download_filters(&mut self, cx: &mut Context<Self>) {
        self.downloads.scope = Default::default();
        self.downloads.filter = Filter::All;
        self.downloads.limit = 50;
        if let Some(input) = &self.download_search_input {
            input.update(cx, |field, cx| field.set_query("", cx));
        }
        self.settings_scroll().set_offset(Default::default());
        cx.notify();
    }

    pub(in crate::hub::preferences) fn open_source_downloads(
        &mut self,
        provider: &'static str,
        local: bool,
        cx: &mut Context<Self>,
    ) {
        self.pick_preference(6, cx);
        self.reset_download_filters(cx);
        self.downloads.view = if local { View::Local } else { View::Tasks };
        self.downloads.scope.provider = Some(provider);
        self.downloads.filter = Filter::Provider(provider);
        self.downloads.show_options = false;
    }

    pub(super) fn matching_offline(&self) -> Vec<&Item> {
        let mut items = self.offline_entries();
        if !self.downloads.scope.query.is_empty() {
            items.retain(|item| {
                self.tracks.get(item.index).is_some_and(|track| {
                    self.downloads.scope.matches_text(
                        &track.title,
                        &track.artist,
                        &track.album,
                        item.id.as_deref().unwrap_or(""),
                    )
                })
            });
        }
        items
    }

    pub(super) fn download_search(
        &mut self,
        width: f32,
        p: ControlPalette,
        cx: &mut Context<Self>,
    ) -> Option<Entity<SearchInput>> {
        let empty = if self.downloads.view == View::Local {
            self.offline.items.is_empty() && self.downloads.filter == Filter::All
        } else {
            self.downloads.tasks.is_empty()
        };
        if empty && !self.downloads.scope.filtered() {
            return None;
        }
        let prompt = tr("歌曲、歌手、专辑或编号", "Song, artist, album or ID");
        let owner = cx.entity().downgrade();
        let input = self.download_search_input.get_or_insert_with(|| {
            cx.new(|cx| {
                let mut field = SearchInput::new("downloads:query".into(), prompt, p, cx);
                field.set_on_change(move |text, _, cx| {
                    let _ = owner.update(cx, |s, cx| {
                        s.downloads.scope.query = text.trim().to_lowercase();
                        s.downloads.limit = 50;
                        cx.notify();
                    });
                });
                field
            })
        });
        input.update(cx, |field, cx| {
            field.set_palette(p, cx);
            field.set_surface(self.surfaces.get(SurfaceTarget::Settings), self.reduced, cx);
            field.set_placeholder(prompt, cx);
            field.set_width(width.clamp(160., 302.), cx);
        });
        Some(input.clone())
    }

    pub(super) fn download_filters(
        &self,
        input: Entity<SearchInput>,
        p: ControlPalette,
        counts: [usize; Status::VALUES.len()],
        len: usize,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let scope = &self.downloads.scope;
        let local = self.downloads.view == View::Local;
        let filtered = if local {
            !scope.query.is_empty() || self.downloads.filter != Filter::All
        } else {
            scope.filtered()
        };
        // The canvas binds Backspace and Escape to Back. Printable keys and
        // Tab continue to the main window and the platform's input handler.
        let field = div().min_w_0().child(input).on_key_down(cx.listener(
            |s, event: &KeyDownEvent, w, cx| {
                if !matches!(event.keystroke.key.as_str(), "backspace" | "escape" | "enter") {
                    return;
                }
                cx.stop_propagation();
                if !event.is_held && event.keystroke.key == "escape"
                    && !s.download_search_input.as_ref().is_some_and(|input| input.read(cx).is_composing(cx))
                {
                    s.focus.get("downloads.view", cx).focus(w, cx);
                }
            },
        ));
        let mut search = actions().child(field).child(note(
            p,
            if local {
                crate::i18n::tracks(len)
            } else if filtered {
                crate::ui_format!("批量操作范围 · {len} 项匹配", "Batch scope · {len} matches")
            } else {
                crate::ui_format!("{len} 项任务", "Tasks · {len}")
            },
        ));
        if filtered {
            search = search.child(
                Button::new("downloads:reset".into(), tr("重置筛选", "Reset filters"))
                    .variant(ButtonVariant::Ghost)
                    .leading_icon(IconSource::builtin(IconKind::Refresh), 13.)
                    .on_click(cx.listener(|s, _, _, cx| s.reset_download_filters(cx)))
                    .into_animated_element(p, self.metrics(), self.reduced)
                    .px(px(8.))
                    .py(px(5.))
                    .text_size(px(12.)),
            );
        }
        let mut bar = column().w_full().gap(px(6.))
            .child(self.pref_row("search", cx).child(search));
        if local {
            return bar;
        }
        let mut states = actions();
        for status in Status::VALUES {
            let count = counts[status as usize];
            let selected = scope.status == status;
            if count == 0 && !selected && status != Status::All {
                continue;
            }
            states = states.child(
                collection_filter_chip(
                    format!("downloads:status:{status:?}"),
                    &format!("{} {count}", status_label(status)),
                    selected,
                    true,
                    p,
                    self.reduced,
                )
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.downloads.scope.status = status;
                    s.downloads.limit = 50;
                    cx.notify();
                })),
            );
        }
        bar = bar.child(self.pref_row("states", cx).child(states));
        let providers: Vec<_> = CATALOG
            .into_iter()
            .filter(|source| {
                scope.provider == Some(source.id)
                    || self
                        .downloads
                        .tasks
                        .iter()
                        .any(|t| t.spec.target.provider() == source.id)
            })
            .collect();
        if providers.len() > 1 || scope.provider.is_some() {
            let mut group = actions();
            for (id, label) in std::iter::once((None, tr("全部音源", "All sources"))).chain(
                providers
                    .into_iter()
                    .map(|source| (Some(source.id), source.display_short())),
            ) {
                group = group.child(
                    collection_filter_chip(
                        format!("downloads:source:{}", id.unwrap_or("all")),
                        label,
                        scope.provider == id,
                        true,
                        p,
                        self.reduced,
                    )
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.downloads.scope.provider = id;
                        s.downloads.limit = 50;
                        cx.notify();
                    })),
                );
            }
            bar = bar.child(self.pref_row("providers", cx).child(group));
        }
        bar
    }
}

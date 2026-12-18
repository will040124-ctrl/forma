//! Local place names belong to the recordings in a district, never the
//! district's slot, colour, camera position or automatically assigned title.
use super::*;
use forma_ui::TextInput;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    io::{self, Write},
    path::PathBuf,
};
use world::Region;

#[derive(Clone, Serialize, Deserialize)]
struct Label {
    title: String,
    anchors: Vec<u64>,
}

#[derive(Default)]
pub(super) struct Names {
    path: Option<PathBuf>,
    labels: Vec<Label>,
    // Default names are unique within one snapshot. Rebuild these bindings
    // whenever the clusters change instead of saving the names as keys.
    active: BTreeMap<String, usize>,
    unreadable: bool,
}

pub(super) struct Editor {
    pub(super) index: usize,
    pub(super) input: gpui::Entity<TextInput>,
}

fn normalize(text: &str) -> Result<String, &'static str> {
    let title = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if title.is_empty() || title.chars().any(char::is_control) {
        return Err("请输入片区名，或选择恢复默认");
    }
    if title.len() > 256 || folia_lyrics::graphemes(&title).len() > 16 {
        return Err("片区名最多 16 个字");
    }
    Ok(title)
}

impl Names {
    pub(super) fn load(world: &World) -> Self {
        Self::read(
            crate::state::app_profile_dir().map(|p| p.join("atlas-names-v1.json")),
            world,
        )
    }

    fn read(path: Option<PathBuf>, world: &World) -> Self {
        let mut names = Self {
            path,
            ..Default::default()
        };
        if let Some(p) = &names.path {
            match std::fs::read(p) {
                Ok(bytes) => match serde_json::from_slice::<Vec<Label>>(&bytes) {
                    Ok(rows)
                        if rows.iter().all(|r| {
                            !r.anchors.is_empty()
                                && r.anchors.len() <= 32
                                && normalize(&r.title).is_ok()
                        }) =>
                    {
                        names.labels = rows
                    }
                    _ => names.unreadable = true,
                },
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(_) => names.unreadable = true,
            }
        }
        names.bind(world);
        names
    }

    fn bind(&mut self, world: &World) {
        self.active.clear();
        let mut candidates = vec![];
        for (id, label) in self.labels.iter().enumerate() {
            for r in &world.regions {
                let hits = label
                    .anchors
                    .iter()
                    .filter(|a| r.anchors.contains(a))
                    .count();
                // Require a majority of the smaller sample. Prefer more
                // evidence, then better coverage. Never name both halves of a split.
                let smaller = label.anchors.len().min(r.anchors.len());
                if hits * 2 > smaller && (hits > 1 || label.anchors.len() == 1) {
                    candidates.push((
                        hits,
                        hits * 100 / label.anchors.len().max(r.anchors.len()),
                        id,
                        &r.name,
                    ));
                }
            }
        }
        candidates.sort_unstable();
        for (_, _, id, name) in candidates.into_iter().rev() {
            if !self.active.values().any(|&n| n == id) {
                self.active.entry(name.clone()).or_insert(id);
            }
        }
    }

    pub(super) fn title<'a>(&'a self, r: &'a Region) -> &'a str {
        self.active
            .get(&r.name)
            .map_or(&r.name, |&i| &self.labels[i].title)
    }

    fn save(&mut self, world: &World, k: usize, value: Option<&str>) -> Result<(), &'static str> {
        let r = world.regions.get(k).ok_or("地图已更新，请重新选择片区")?;
        if self.unreadable {
            return Err("无法读取原有片区名，已保留原文件");
        }
        if r.anchors.is_empty() {
            return Err("请先完成片区声音分析");
        }
        let mut next = self.labels.clone();
        if let Some(&id) = self.active.get(&r.name) {
            next.remove(id);
        }
        if let Some(text) = value {
            let title = normalize(text)?;
            if world.regions.iter().enumerate().any(|(j, other)| {
                j != k
                    && (self.title(other).eq_ignore_ascii_case(&title)
                        || other.name.eq_ignore_ascii_case(&title))
            }) {
                return Err("这座地图已有同名片区");
            }
            if title != r.name {
                next.push(Label {
                    title,
                    anchors: r.anchors.clone(),
                });
            }
        }
        if let Some(path) = &self.path {
            let write = || -> io::Result<()> {
                let dir = path.parent().unwrap();
                std::fs::create_dir_all(dir)?;
                let mut temp = tempfile::NamedTempFile::new_in(dir)?;
                temp.write_all(&serde_json::to_vec(&next)?)?;
                temp.as_file().sync_all()?;
                temp.persist(path).map_err(|e| e.error)?;
                Ok(())
            };
            write().map_err(|_| "片区名保存失败，请检查目录权限")?;
        } else if !cfg!(test) {
            return Err("找不到配置目录，片区名未保存");
        }
        self.labels = next;
        self.bind(world);
        Ok(())
    }
}

impl AppState {
    pub(super) fn name_district(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        let Some(r) = self
            .atlas
            .sheet
            .as_ref()
            .and_then(|s| s.world.regions.get(index))
        else {
            return;
        };
        let initial = self.atlas.names.title(r);
        let palette = self.palette();
        let owner = cx.entity().downgrade();
        let input = cx.new(|cx| {
            let mut field = TextInput::new("atlas:place".into(), r.name.clone(), palette, cx);
            if initial != r.name {
                field.set_value(initial, cx);
            }
            field.set_on_change(move |_, _, cx| {
                let _ = owner.update(cx, |_, cx| cx.notify());
            });
            field
        });
        self.atlas.drag = None;
        self.atlas.flight = None;
        self.atlas.hover = None;
        self.atlas.over = Some(index);
        self.hub_focus_pending = false;
        input.read(cx).focus_handle().focus(w, cx);
        self.atlas.naming = Some(Editor { index, input });
        cx.notify();
    }

    pub(in crate::hub) fn finish_naming(
        &mut self,
        save: bool,
        reset: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if save
            && let Some(edit) = &self.atlas.naming
            && let Some(sheet) = &self.atlas.sheet
        {
            let value = (!reset).then(|| edit.input.read(cx).value());
            if let Err(error) = self.atlas.names.save(&sheet.world, edit.index, value) {
                self.show_toast(error, self.palette().accent, cx);
                return;
            }
            // A background layout requested before this save might have read old names.
            self.atlas.ticket = Rc::new(());
            self.atlas.working = false;
        }
        self.atlas.naming = None;
        self.atlas.over = None;
        self.hub_focus.focus(w, cx);
        cx.notify();
    }

    pub(in crate::hub) fn naming_district(&self) -> bool {
        self.atlas.open && self.atlas.naming.is_some()
    }

    pub(super) fn naming_bar(&self, width: f32, h: f32, cx: &mut Context<Self>) -> AnyElement {
        use ButtonVariant::{Ghost, Primary, Tinted};
        let edit = self.atlas.naming.as_ref().unwrap();
        let k = edit.index;
        let regions = &self.atlas.sheet.as_ref().unwrap().world.regions;
        let r = &regions[k];
        let n = regions.len();
        let narrow = width < 730.;
        let p = self.palette();
        let input = edit.input.clone();
        let default = r.name.clone();
        let field_width = (width - if narrow { 330. } else { 475. }).clamp(120., 340.);
        input.update(cx, |field, cx| {
            field.set_palette(p, cx);
            field.set_width(field_width, cx);
        });
        div()
            .w_full()
            .h(px(h))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(6.))
            .when(n > 1, |d| {
                d.child(self.atlas_button(
                    "atlas:prev-name",
                    "‹",
                    Ghost,
                    move |s, w, cx| s.name_district((k + n - 1) % n, w, cx),
                    cx,
                ))
            })
            .child(
                div()
                    .min_w_0()
                    .max_w(px(if narrow { 77. } else { 160. }))
                    .truncate()
                    .font_family(
                        crate::lyrics_page::display_family(
                            cx.text_system(),
                            crate::lyrics_page::LyricStyle::Monet,
                        )
                        .unwrap_or("Microsoft YaHei UI"),
                    )
                    .text_size(px(if narrow { 18. } else { 22. }))
                    .text_color(rgb(p.text))
                    .child(self.atlas.names.title(r).to_owned()),
            )
            .when(n > 1, |d| {
                d.child(self.atlas_button(
                    "atlas:next-name",
                    "›",
                    Ghost,
                    move |s, w, cx| s.name_district((k + 1) % n, w, cx),
                    cx,
                ))
            })
            .child(div().w(px(field_width)).flex_none().child(input))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(rgb(p.text_muted))
                    .text_size(px(11.))
                    .child(if narrow {
                        String::new()
                    } else {
                        format!("默认 · {default}    最多 16 字")
                    }),
            )
            .child(self.atlas_button(
                "atlas:default-name",
                if narrow { "默认" } else { "恢复默认" },
                Tinted,
                |s, w, cx| s.finish_naming(true, true, w, cx),
                cx,
            ))
            .child(self.atlas_button(
                "atlas:cancel-name",
                "取消",
                Ghost,
                |s, w, cx| s.finish_naming(false, false, w, cx),
                cx,
            ))
            .child(self.atlas_button(
                "atlas:save-name",
                "保存",
                Primary,
                |s, w, cx| s.finish_naming(true, false, w, cx),
                cx,
            ))
            .on_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                let key = e.keystroke.key.as_str();
                if !matches!(key, "escape" | "enter") {
                    return;
                }
                cx.stop_propagation();
                if !e.is_held
                    && !s
                        .atlas
                        .naming
                        .as_ref()
                        .is_some_and(|x| x.input.read(cx).is_composing())
                {
                    s.finish_naming(key == "enter", false, w, cx);
                }
            }))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world(ids: &[&[u64]]) -> World {
        World {
            regions: ids
                .iter()
                .enumerate()
                .map(|(i, group)| Region {
                    name: format!("远岛{i}"),
                    color: i,
                    center: [0., 0.],
                    axes: [0., 0.],
                    members: vec![],
                    anchors: group.to_vec(),
                    bpm: None,
                    genre: None,
                })
                .collect(),
            ..Default::default()
        }
    }

    #[test]
    fn labels_follow_recordings_across_restart_reorder_and_reset() {
        let tmp = tempfile::tempdir().unwrap();
        let path = Some(tmp.path().join("names.json"));
        let first = world(&[&[1, 2, 3], &[4, 5, 6]]);
        let mut n = Names::read(path.clone(), &first);
        n.save(&first, 0, Some("  栖迟  湾 ")).unwrap();
        assert!(n.save(&first, 1, Some("栖迟 湾")).is_err());
        let next = world(&[&[4, 5, 7], &[2, 1, 9]]);
        let mut n = Names::read(path.clone(), &next);
        assert_eq!(n.title(&next.regions[1]), "栖迟 湾");
        assert_eq!(n.title(&next.regions[0]), "远岛0");
        n.save(&next, 1, None).unwrap();
        assert!(Names::read(path, &first).labels.is_empty());
    }

    #[test]
    fn one_label_cannot_clone_itself_or_overwrite_a_broken_file() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("names.json");
        let old = world(&[&[11, 12, 13, 14]]);
        let mut n = Names::default();
        n.save(&old, 0, Some("Moon Bay")).unwrap();
        n.bind(&world(&[&[11, 12], &[13, 14]]));
        assert_eq!(n.active.len(), 1);
        n.bind(&world(&[&[66, 77]]));
        assert!(n.active.is_empty());
        assert!(normalize(" ").is_err());
        assert!(normalize(&"鲸".repeat(17)).is_err());
        std::fs::write(&file, "broken").unwrap();
        let mut n = Names::read(Some(file.clone()), &old);
        assert!(n.save(&old, 0, Some("鲸落")).is_err());
        assert_eq!(std::fs::read_to_string(file).unwrap(), "broken");
    }
}

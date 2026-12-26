//! Optional album metadata lives in the Forma profile. The tag editor and the
//! playback engine still see the original files, even after editing this sheet.
use super::*;
use forma_ui::TextInput;
pub(crate) use store::album_keys;
use store::{Data, Picture, Rows, Suggestions};

mod store;
#[cfg(test)]
mod tests;
mod view;

pub(super) struct Library {
    root: Option<PathBuf>,
    rows: Arc<Rows>,
    by_track: Vec<usize>,
    damaged: bool,
    sheet: Option<Sheet>,
    saving: bool,
    revision: u64,
}

enum Sheet {
    Browse {
        search: Entity<TextInput>,
        matches: Arc<Vec<usize>>,
        scroll: gpui::UniformListScrollHandle,
    },
    Edit(Box<Editor>),
}

struct Editor {
    key: Arc<str>,
    index: usize,
    title: String,
    artist: String,
    source: Data,
    fields: [Entity<TextInput>; 3],
    art: Option<String>,
    picture: Option<Picture>,
    status: String,
    busy: bool,
    ticket: Rc<()>,
}

impl Library {
    pub(super) fn load() -> Self {
        let root = app_profile_dir();
        let result = root.as_deref().map(store::load).transpose();
        let damaged = result.is_err();
        Self {
            root,
            rows: Arc::new(result.ok().flatten().unwrap_or_default()),
            by_track: Vec::new(),
            damaged,
            sheet: None,
            saving: false,
            revision: 0,
        }
    }
    fn editor(&self) -> Option<&Editor> {
        if let Some(Sheet::Edit(e)) = &self.sheet {
            Some(e)
        } else {
            None
        }
    }
    fn editor_mut(&mut self) -> Option<&mut Editor> {
        if let Some(Sheet::Edit(e)) = &mut self.sheet {
            Some(e)
        } else {
            None
        }
    }
    fn details(&self, a: &hub::AlbumGroup) -> Option<&Data> {
        self.rows.get(a.info_key.as_ref())
    }
}

fn fields(p: ControlPalette, values: &Data, cx: &mut Context<AppState>) -> [Entity<TextInput>; 3] {
    [
        ("album:year", crate::i18n::text("例如 1997", "e.g. 1997"), &values.year),
        ("album:genre", crate::i18n::text("例如 爵士", "e.g. Jazz"), &values.genre),
        ("album:label", crate::i18n::text("厂牌或发行公司", "Label or publisher"), &values.label),
    ]
    .map(|(id, hint, value)| {
        cx.new(|cx| {
            let mut field = TextInput::new(id.into(), hint, p, cx);
            if !value.is_empty() {
                field.set_value(value, cx);
            }
            field
        })
    })
}

impl Editor {
    fn read(&self, cx: &Context<AppState>) -> Data {
        let read = |i: usize| self.fields[i].read(cx).value().trim().to_string();
        Data {
            year: read(0),
            genre: read(1),
            label: read(2),
            art: self.art.clone(),
        }
    }
    fn replace_picture(&mut self, picture: Option<Picture>, cx: &mut Context<AppState>) {
        if let Some(old) = self.picture.take() {
            cx.drop_image(old.preview, None);
        }
        self.art = picture.as_ref().map(|p| p.digest.clone());
        self.picture = picture;
    }
    fn fill(&mut self, result: Suggestions, p: ControlPalette, cx: &mut Context<AppState>) {
        let old = self.read(cx);
        let mut next = old.clone();
        if next.year.is_empty() {
            next.year = result.fields.year;
        }
        if next.genre.is_empty() {
            next.genre = result.fields.genre;
        }
        if next.label.is_empty() {
            next.label = result.fields.label;
        }
        let text_changed = old != next;
        if text_changed {
            self.fields = fields(p, &next, cx);
        }
        let pic_changed = result.picture.is_some() && self.art.is_none();
        if pic_changed {
            self.replace_picture(result.picture, cx);
        }
        self.status = if result.ambiguous {
            crate::i18n::text("部分标签不一致，冲突项请手动填写", "Some tags disagree. Fill in the conflicting fields.")
        } else if text_changed || pic_changed {
            crate::i18n::text("已读取本地资料，确认后点保存", "Local details loaded. Review and save.")
        } else {
            crate::i18n::text("未找到可补充的内容，已有资料保持不变", "Nothing to add. Current details were kept.")
        }
        .into();
    }
}

fn original(album: &hub::AlbumGroup, tracks: &[forma_library::Track]) -> Data {
    let mut genres = album
        .indices
        .iter()
        .filter_map(|&i| tracks.get(i)?.genre.as_deref())
        .filter(|g| !g.is_empty());
    let genre = genres
        .next()
        .filter(|g| genres.all(|s| s.eq_ignore_ascii_case(g)))
        .unwrap_or("")
        .to_string();
    let year = album
        .published
        .and_then(hub::release_year)
        .map(|y| y.to_string())
        .unwrap_or_default();
    Data {
        year,
        genre,
        ..Data::default()
    }
}

impl AppState {
    pub(crate) fn album_info_open(&self) -> bool {
        self.album_info.sheet.is_some()
    }

    pub(crate) fn close_album_info(&mut self, cx: &mut Context<Self>) {
        if self.album_info.saving {
            return;
        }
        if let Some(e) = self.album_info.editor_mut() {
            e.replace_picture(None, cx);
        }
        self.album_info.sheet = None;
        cx.notify();
    }

    pub(crate) fn open_album_info(&mut self, cx: &mut Context<Self>) {
        if self.album_info.saving {
            return;
        }
        self.close_album_info(cx);
        let owner = cx.entity().downgrade();
        let p = self.palette();
        let search = cx.new(|cx| {
            let mut field = TextInput::new("album:search".into(), crate::i18n::text("搜索专辑或艺术家", "Search albums or artists"), p, cx);
            field.set_on_change(move |query, _, cx| {
                let _ = owner.update(cx, |s, cx| s.filter_album_info(query, cx));
            });
            field
        });
        self.album_info.sheet = Some(Sheet::Browse {
            search,
            matches: Arc::new((0..self.album_shelf.len()).collect()),
            scroll: Default::default(),
        });
        cx.notify();
    }
    fn filter_album_info(&mut self, query: &str, cx: &mut Context<Self>) {
        let Some(Sheet::Browse {
            matches, scroll, ..
        }) = &mut self.album_info.sheet
        else {
            return;
        };
        let query = query.trim().to_lowercase();
        *matches = Arc::new(
            self.album_shelf
                .iter()
                .enumerate()
                .filter_map(|(i, a)| {
                    (query.is_empty()
                        || a.title.to_lowercase().contains(&query)
                        || a.artist.to_lowercase().contains(&query))
                    .then_some(i)
                })
                .collect(),
        );
        *scroll = Default::default();
        cx.notify();
    }

    pub(super) fn index_album_info(&mut self) {
        self.album_info.by_track = vec![usize::MAX; self.tracks.len()];
        for (i, album) in self.album_shelf.iter().enumerate() {
            for &index in &album.indices {
                self.album_info.by_track[index] = i;
            }
        }
    }

    fn album_for_track(&self, track: usize) -> Option<&hub::AlbumGroup> {
        self.album_shelf.get(*self.album_info.by_track.get(track)?)
    }

    pub(super) fn refresh_album_info(&mut self, cx: &mut Context<Self>) {
        if let Some(Sheet::Browse { search, .. }) = &self.album_info.sheet {
            self.filter_album_info(&search.read(cx).value().to_string(), cx);
        }
    }

    pub(crate) fn edit_album_info(&mut self, track: usize, cx: &mut Context<Self>) {
        if self.album_info.saving {
            return;
        }
        let Some(album) = self.album_for_track(track) else {
            return;
        };
        let source = original(album, &self.tracks);
        let mut values = self.album_info.details(album).cloned().unwrap_or_default();
        if values.year.is_empty() {
            values.year = source.year.clone();
        }
        if values.genre.is_empty() {
            values.genre = source.genre.clone();
        }
        let fields = fields(self.palette(), &values, cx);
        self.album_info.sheet = Some(Sheet::Edit(Box::new(Editor {
            key: album.info_key.clone(),
            index: self.album_info.by_track[track],
            title: album.title.clone(),
            artist: album.artist.clone(),
            source,
            fields,
            art: values.art,
            picture: None,
            busy: false,
            ticket: Rc::new(()),
            status: crate::i18n::text("仅保存到 Forma，不修改音频文件", "Saved in Forma only. Audio files stay unchanged.").into(),
        })));
        cx.notify();
    }

    fn album_for_editor(&self) -> Option<&hub::AlbumGroup> {
        let e = self.album_info.editor()?;
        self.album_shelf
            .get(e.index)
            .filter(|a| a.info_key == e.key)
            .or_else(|| self.album_shelf.iter().find(|a| a.info_key == e.key))
    }

    // Called on demand from the shelf, not during every frame.
    pub(crate) fn append_album_info(&self, album: &hub::AlbumGroup, parts: &mut Vec<String>) {
        let meta = self.album_info.details(album);
        if let Some(year) = meta.map(|m| &m.year).filter(|s| !s.is_empty()) {
            parts.push(year.clone());
        } else if let Some(year) = album.published.and_then(hub::release_year) {
            parts.push(year.to_string());
        }
        if let Some(m) = meta {
            if !m.genre.is_empty() {
                parts.push(m.genre.clone());
            }
            if !m.label.is_empty() {
                parts.push(m.label.clone());
            }
        }
    }

    pub(crate) fn album_art_override(&self, i: usize) -> Option<PathBuf> {
        let name = self
            .album_info
            .details(self.album_for_track(i)?)?
            .art
            .as_deref()?;
        Some(store::art_path(self.album_info.root.as_deref()?, name))
    }
    pub(crate) fn effective_genre(&self, i: usize) -> Option<&str> {
        self.album_for_track(i)
            .and_then(|a| self.album_info.details(a))
            .map(|data| data.genre.as_str())
            .filter(|s| !s.is_empty())
            .or_else(|| self.tracks.get(i)?.genre.as_deref())
    }
    pub(crate) fn album_info_revision(&self) -> u64 {
        self.album_info.revision
    }

    fn reset_album_info(&mut self, cx: &mut Context<Self>) {
        let p = self.palette();
        if let Some(e) = self.album_info.editor_mut() {
            e.fields = fields(p, &e.source, cx);
            e.replace_picture(None, cx);
            e.status = crate::i18n::text("保存后恢复音频原有的资料和封面", "Save to restore the original metadata and cover.").into();
            cx.notify();
        }
    }

    fn read_album_info(&mut self, cx: &mut Context<Self>) {
        let Some(a) = self.album_for_editor() else {
            return;
        };
        let mut files: Vec<_> = a
            .indices
            .iter()
            .filter_map(|&i| Some(self.tracks.get(i)?.path.clone()))
            .collect();
        files.sort();
        files.dedup();
        let Some(e) = self.album_info.editor_mut() else {
            return;
        };
        let need_cover = e.art.is_none();
        e.busy = true;
        e.status = crate::i18n::text("正在读取本地标签和封面…", "Reading tags and artwork…").into();
        let ticket = e.ticket.clone();
        let job = cx
            .background_executor()
            .spawn(async move { store::suggest(files, need_cover) });
        cx.spawn(async move |weak, cx| {
            let result = job.await;
            let _ = weak.update(cx, |s, cx| {
                let p = s.palette();
                if let Some(e) = s.album_info.editor_mut()
                    && Rc::ptr_eq(&ticket, &e.ticket)
                {
                    e.busy = false;
                    e.fill(result, p, cx);
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn choose_album_cover(&mut self, cx: &mut Context<Self>) {
        let Some(e) = self.album_info.editor_mut() else {
            return;
        };
        e.busy = true;
        e.status = crate::i18n::text("正在选择封面…", "Choosing artwork…").into();
        let ticket = e.ticket.clone();
        let picker = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(crate::i18n::text("选择专辑封面", "Choose album cover").into()),
        });
        cx.spawn(async move |weak, cx| {
            let path = picker
                .await
                .ok()
                .and_then(Result::ok)
                .flatten()
                .and_then(|paths| paths.into_iter().next());
            let pic = cx
                .background_executor()
                .spawn(async move { path.map(|p| Picture::load(&p)) })
                .await;
            let _ = weak.update(cx, |s, cx| {
                if let Some(e) = s.album_info.editor_mut()
                    && Rc::ptr_eq(&ticket, &e.ticket)
                {
                    e.busy = false;
                    e.status = match pic {
                        Some(Some(pic)) => {
                            e.replace_picture(Some(pic), cx);
                            crate::i18n::text("封面已预览，保存后会保留独立副本", "Artwork ready. Saving keeps a separate copy.")
                        }
                        Some(None) => crate::i18n::text("无法读取这张图片，请选择 JPG、PNG 或 WebP", "Choose a readable JPG, PNG or WebP image."),
                        None => crate::i18n::text("已取消选择封面", "Cover selection cancelled"),
                    }
                    .into();
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }
    fn save_album_info(&mut self, cx: &mut Context<Self>) {
        if self.album_info.damaged || self.album_info.saving || self.album_for_editor().is_none() {
            return;
        }
        let Some(e) = self.album_info.editor_mut() else {
            return;
        };
        if e.busy || e.title.trim().is_empty() {
            return;
        }
        let mut data = e.read(cx);
        if let Err(message) = data.validate() {
            e.status = message.into();
            cx.notify();
            return;
        }
        if data.year == e.source.year {
            data.year.clear();
        }
        if data.genre == e.source.genre {
            data.genre.clear();
        }
        let pic = e.picture.clone();
        let id = e.key.to_string();
        e.status = crate::i18n::text("正在保存到曲库…", "Saving to library…").into();
        let root = self.album_info.root.clone();
        let rows = self.album_info.rows.clone();
        self.album_info.saving = true;
        let job = cx.background_executor().spawn(async move {
            let mut next = (*rows).clone();
            data.update(&mut next, id);
            let root = root.ok_or_else(|| std::io::Error::other("missing profile"))?;
            store::commit(&root, &next, pic.as_ref())?;
            Ok::<_, std::io::Error>(next)
        });
        cx.spawn(async move |weak, cx| {
            let result = job.await;
            let _ = weak.update(cx, |s, cx| {
                s.album_info.saving = false;
                match result {
                    Ok(rows) => {
                        s.album_info.rows = Arc::new(rows);
                        s.album_info.revision = s.album_info.revision.wrapping_add(1);
                        s.library_mgr.pending_artwork_invalidation = true;
                        s.shelf_cache = Default::default();
                        s.close_album_info(cx);
                        s.show_toast(crate::i18n::text("已更新专辑资料", "Album details updated"), s.palette().accent, cx);
                    }
                    Err(_) => {
                        if let Some(e) = s.album_info.editor_mut() {
                            e.status = crate::i18n::text("未保存，请检查配置目录的空间和写入权限", "Can’t save. Check disk space and write access.").into();
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

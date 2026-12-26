//! Exchange the selected timeline only. No playback state, lyric file, or
//! recording-specific choices are part of a portable theme.
use super::{
    AppState, Entry, MAX_BYTES, SceneEngine, Theme, directory, read_theme_bytes, studio, tr,
};
use gpui::Context;
use std::{
    io::{self, Write},
    path::{Path, PathBuf},
    sync::Arc,
};

pub(super) enum Transfer {
    Importing,
    Exporting,
    Imported {
        glass: bool,
        name: String,
        file: String,
    },
    Exported(String),
    NoRainDocument,
    Failed(String),
}

impl SceneEngine {
    pub(crate) fn transferring(&self) -> bool {
        matches!(
            self.transfer,
            Some(Transfer::Importing | Transfer::Exporting)
        )
    }

    pub(crate) fn busy(&self) -> bool {
        self.loading || self.editing() || self.transferring()
    }

    pub(crate) fn transfer_notice(&self) -> Option<(String, bool)> {
        let status = self.transfer.as_ref()?;
        let message = match status {
            Transfer::Importing => tr("正在导入主题…", "Importing theme…").into(),
            Transfer::Exporting => tr("正在导出主题…", "Exporting theme…").into(),
            Transfer::Imported { glass, name, file } => {
                let group = if *glass {
                    tr("雨窗主题", "Rain themes")
                } else {
                    tr("墙面与空间主题", "Wall and space themes")
                };
                crate::ui_format!(
                    "已导入「{name}」({file})。在「{group}」中选中它即可应用。",
                    "Imported {name} ({file}). Select it under {group} to apply it."
                )
            }
            Transfer::Exported(file) => {
                crate::ui_format!("主题已导出到 {file}", "Theme exported to {file}")
            }
            Transfer::NoRainDocument => tr(
                "内置雨窗没有 JSON 文件。请先编辑并另存，选中副本后再导出。",
                "Built-in rain has no JSON file. Edit and save a copy, then select it to export.",
            )
            .into(),
            Transfer::Failed(message) => message.clone(),
        };
        Some((message, matches!(status, Transfer::Failed(_))))
    }
}

fn import(path: &Path, dir: &Path, reserved: &[String]) -> Result<Entry, String> {
    if !path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("json"))
        || !path.is_file()
    {
        return Err(tr("请选择 JSON 主题文件", "Choose a JSON theme file").into());
    }
    // The same bounded read and parser as the directory scanner. The studio
    // writer validates before creating anything and reserves a fresh name.
    let bytes = read_theme_bytes(path)?;
    let (file, theme) = studio::write_copy(dir, &bytes, reserved, "import")?;
    Ok(Entry {
        id: format!("file/{file}"),
        theme,
    })
}

fn file_name(theme: &Theme) -> String {
    let name = theme
        .name()
        .replace(['<', '>', ':', '"', '/', '\\', '|', '?', '*'], "_");
    // A fixed prefix also keeps reserved Windows names such as CON usable.
    format!("Forma - {}.json", name.trim().trim_end_matches('.'))
}

fn export(mut path: PathBuf, theme: &Theme) -> Result<String, String> {
    if !path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("json"))
    {
        path.as_mut_os_string().push(".json");
    }
    let doc = theme.document()?;
    let mut bytes = serde_json::to_vec_pretty(&doc).map_err(|e| e.to_string())?;
    if bytes.len() > MAX_BYTES {
        bytes = serde_json::to_vec(&doc).map_err(|e| e.to_string())?;
    }
    Theme::parse(&bytes)?;
    let folder = path
        .parent()
        .ok_or(tr("无效的输出目录", "Invalid destination folder"))?;
    let mut file = tempfile::NamedTempFile::new_in(folder)
        .map_err(|_| tr("无法写入目录", "Folder isn’t writable"))?;
    file.write_all(&bytes)
        .and_then(|_| file.as_file().sync_all())
        .map_err(|_| tr("导出失败", "Export failed"))?;
    file.persist_noclobber(&path).map_err(|e| {
        if e.error.kind() == io::ErrorKind::AlreadyExists {
            tr(
                "文件已经存在，请换一个名称",
                "File already exists. Use a new name.",
            )
        } else {
            tr("不能创建文件", "Can’t create the file")
        }
    })?;
    Ok(path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned())
}

fn failure(reason: String) -> Transfer {
    let detail = if crate::i18n::wide() {
        super::english_issue(&reason)
    } else {
        reason
    };
    Transfer::Failed(detail.chars().take(180).collect())
}

fn picker_error() -> Transfer {
    Transfer::Failed(tr("无法打开文件选择器", "Couldn’t open the file picker.").into())
}

impl AppState {
    fn finish_theme_transfer(&mut self, status: Option<Transfer>, cx: &mut Context<Self>) {
        self.scenes.transfer = status;
        if let Some((message, failed)) = self.scenes.transfer_notice() {
            let palette = self.palette();
            self.show_toast(
                message,
                if failed {
                    palette.error
                } else {
                    palette.accent
                },
                cx,
            );
        }
        cx.notify();
    }

    pub(crate) fn import_theme(&mut self, cx: &mut Context<Self>) {
        if self.scenes.busy() {
            return;
        }
        let Some(dir) = directory() else {
            return self.finish_theme_transfer(
                Some(Transfer::Failed(
                    tr("主题目录不可用", "Themes folder unavailable").into(),
                )),
                cx,
            );
        };
        self.scenes.transfer = Some(Transfer::Importing);
        let reserved = self.scenes.reserved_names();
        let prompt = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr("请选择 JSON 主题文件", "Choose a JSON theme file").into()),
        });
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = match prompt.await {
                Ok(Ok(Some(paths))) => match paths.into_iter().next() {
                    Some(path) => Some(
                        cx.background_executor()
                            .spawn(async move { import(&path, &dir, &reserved) })
                            .await
                            .map_err(failure),
                    ),
                    None => None,
                },
                Ok(Ok(None)) => None,
                _ => Some(Err(picker_error())),
            };
            let _ = this.update(cx, |s, cx| {
                let status = result.map(|result| match result {
                    Ok(entry) => {
                        let glass = entry.theme.surface().glass();
                        let name = entry.theme.name().to_owned();
                        let file = entry.file_name().unwrap_or_default().to_owned();
                        // Only reveal the new page. Resolving the whole directory
                        // here could switch an active timeline during playback.
                        s.scenes.entries.push(entry);
                        s.reveal_imported_theme(glass, cx);
                        Transfer::Imported { glass, name, file }
                    }
                    Err(error) => error,
                });
                s.finish_theme_transfer(status, cx);
            });
        })
        .detach();
    }

    pub(crate) fn export_theme(&mut self, glass: bool, cx: &mut Context<Self>) {
        if self.scenes.busy() {
            return;
        }
        // Freeze the document at click time. Default relief actually renders
        // wall.json. The studio's rain starter is not the built-in renderer.
        let Some(theme) = self.scenes.active[usize::from(glass)]
            .clone()
            .or_else(|| (!glass).then(|| Arc::new(super::wall().clone())))
        else {
            return self.finish_theme_transfer(Some(Transfer::NoRainDocument), cx);
        };
        self.scenes.transfer = Some(Transfer::Exporting);
        let folder = std::env::var_os("USERPROFILE")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let prompt = cx.prompt_for_new_path(&folder, Some(&file_name(&theme)));
        cx.notify();
        cx.spawn(async move |this, cx| {
            let status = match prompt.await {
                Ok(Ok(Some(path))) => Some(
                    match cx
                        .background_executor()
                        .spawn(async move { export(path, &theme) })
                        .await
                    {
                        Ok(file) => Transfer::Exported(file),
                        Err(error) => failure(error),
                    },
                ),
                Ok(Ok(None)) => None,
                _ => Some(picker_error()),
            };
            let _ = this.update(cx, |s, cx| s.finish_theme_transfer(status, cx));
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn theme_exchange_round_trips_the_real_wall_document_without_replacing_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let wall = super::super::wall();
        let path = dir.path().join("墙面.json");
        assert_eq!(export(dir.path().join("墙面"), wall).unwrap(), "墙面.json");
        let original = fs::read(&path).unwrap();
        let another = Theme::parse(super::super::ATRIUM).unwrap();
        assert!(export(path.clone(), &another).is_err());
        assert_eq!(fs::read(&path).unwrap(), original);
        let library = dir.path().join("themes");
        let entry = import(&path, &library, &["IMPORT-001.JSON".into()]).unwrap();
        assert_eq!(entry.file_name(), Some("import-002.json"));
        assert_eq!(entry.theme.document().unwrap(), wall.document().unwrap());
        let copy = import(&path, &library, &["import-001.json".into()]).unwrap();
        assert_eq!(copy.file_name(), Some("import-003.json"));
        assert_eq!(fs::read(library.join("import-002.json")).unwrap(), original);
    }

    #[test]
    fn theme_import_rejects_invalid_or_oversized_json_before_creating_a_copy() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("theme.json");
        let library = dir.path().join("themes");
        fs::write(&file, b"{}").unwrap();
        assert!(import(&file, &library, &[]).is_err());
        let mut large = super::super::ATRIUM.to_vec();
        large.resize(MAX_BYTES + 1, b' ');
        fs::write(&file, large).unwrap();
        assert!(import(&file, &library, &[]).is_err());
        assert!(!library.exists());
    }
}

//! UTF-8 M3U and M3U8. Local rows are ordinary paths. For Forma round trips,
//! provider IDs are opaque references and never include playback URLs or credentials.
use super::*;
use crate::netease::OnlineSong;
use std::collections::HashMap;
use std::{
    io::{Read, Write},
    path::Path,
};

const LIMIT: u64 = 32 * 1024 * 1024;
fn m3u(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("m3u") || e.eq_ignore_ascii_case("m3u8"))
}
fn write_m3u(path: &Path, tracks: &[QueueTrack]) -> std::io::Result<()> {
    let mut temp = tempfile::NamedTempFile::new_in(path.parent().unwrap_or(Path::new(".")))?;
    let mut f = std::io::BufWriter::new(&mut temp);
    writeln!(f, "#EXTM3U")?;
    for t in tracks {
        match t {
            QueueTrack::Local(path, cue) => {
                if let Some(c) = cue {
                    writeln!(f, "#FORMA-CUE:{c}")?;
                }
                let raw = path.to_string_lossy();
                if raw.contains(['\r', '\n']) {
                    return Err(std::io::Error::other("invalid path"));
                }
                writeln!(f, "{raw}")?;
            }
            QueueTrack::Online(song) => {
                let mut meta = song.clone();
                meta.cover_url = None;
                let title = format!("{} - {}", song.artist, song.title).replace(['\n', '\r'], " ");
                writeln!(f, "#EXTINF:{},{title}", song.duration.round() as i64)?;
                writeln!(f, "#FORMA-ONLINE:{}", serde_json::to_string(&meta)?)?;
                writeln!(f, "forma://track")?;
            }
        }
    }
    f.flush()?;
    drop(f);
    if temp.as_file().metadata()?.len() > LIMIT {
        return Err(std::io::Error::other("playlist too large"));
    }
    temp.persist(path).map_err(|e| e.error)?;
    Ok(())
}

fn read_m3u(path: &Path) -> Result<Vec<QueueTrack>, &'static str> {
    if !m3u(path) {
        return Err(t("请选择 .m3u 或 .m3u8 文件", "Choose an .m3u or .m3u8 file"));
    }
    let mut text = String::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(LIMIT + 1).read_to_string(&mut text))
        .map_err(|_| t("无法读取，请选择 UTF-8 编码的歌单", "Couldn’t read this playlist. Choose a UTF-8 file."))?;
    if text.len() as u64 > LIMIT {
        return Err(t("歌单超过 32 MB", "Playlist exceeds 32 MB"));
    }
    let base = path.parent().unwrap_or(Path::new("."));
    let mut out = Vec::new();
    let mut cue = None;
    let mut song = None;
    for line in text
        .trim_start_matches('\u{feff}')
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if let Some(value) = line.strip_prefix("#FORMA-CUE:") {
            cue = value
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite() && *v >= 0.);
        } else if let Some(value) = line.strip_prefix("#FORMA-ONLINE:") {
            song = serde_json::from_str::<OnlineSong>(value)
                .ok()
                .filter(|s| crate::netease::valid_online_id(&s.provider, &s.id));
        } else if line.starts_with('#') {
            continue;
        } else if line == "forma://track" {
            if let Some(mut s) = song.take() {
                s.cover_url = None;
                out.push(QueueTrack::Online(s));
            }
            cue = None;
        } else {
            song = None;
            let offset = cue.take();
            if line.contains("://") || line.contains('\0') {
                continue;
            }
            let full = base.join(line);
            let normalized = std::path::absolute(&full).unwrap_or(full);
            out.push(QueueTrack::Local(normalized, offset));
        }
    }
    if out.is_empty() {
        return Err(t("未发现本地文件或 Forma 在线曲目，暂不支持网络流地址", "No local files or Forma tracks found. Stream URLs are unsupported."));
    }
    Ok(out)
}

impl AppState {
    pub(super) fn normalize_playlist_paths(&self, entries: &mut [QueueTrack]) {
        if !entries.iter().any(|t| matches!(t, QueueTrack::Local(..))) {
            return;
        }
        let paths: HashMap<_, _> = self
            .tracks
            .iter()
            .map(|t| (forma_library::TrackKey::from_track(t).path, &t.path))
            .collect();
        for t in entries {
            if let QueueTrack::Local(path, cue) = t
                && let Some(exact) = paths.get(&forma_library::TrackKey::new(path, *cue).path)
            {
                *path = (*exact).clone();
            }
        }
    }

    pub(super) fn playlist_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let prompt = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t("导入 UTF-8 M3U / M3U8", "Import UTF-8 M3U or M3U8").into()),
        });
        cx.spawn_in(window, async move |weak, cx| {
            let Ok(Ok(Some(paths))) = prompt.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let name = path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let result = cx
                .background_executor()
                .spawn(async move { read_m3u(&path) })
                .await;
            let _ = weak.update(cx, |s, cx| match result {
                Ok(mut entries) => {
                    s.normalize_playlist_paths(&mut entries);
                    if !s.import_named_playlist(name, entries, cx) {
                        s.show_toast(t("请等待当前歌单保存后重试", "Wait for the current playlist to finish saving"), s.palette().error, cx);
                    }
                }
                Err(e) => s.show_toast(e, s.palette().error, cx),
            });
        })
        .detach();
    }

    pub(super) fn playlist_export(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(m) = &self.playlist_manager else {
            return;
        };
        let tracks = m.selection();
        let name = m
            .list
            .name
            .replace(['<', '>', ':', '"', '/', '\\', '|', '?', '*'], "_");
        let start = self
            .library_dirs
            .first()
            .map(PathBuf::as_path)
            .unwrap_or(Path::new("."));
        let prompt = cx.prompt_for_new_path(start, Some(&format!("{name}.m3u8")));
        cx.spawn_in(window, async move |weak, cx| {
            let Ok(Ok(Some(mut path))) = prompt.await else {
                return;
            };
            if path.extension().is_none() && path.with_extension("m3u8").exists() {
                let _ = weak.update(cx, |s, cx| {
                    s.show_toast(
                        t("同名 M3U8 文件已存在，请指定完整文件名", "An M3U8 with that name exists. Enter the full file name."),
                        s.palette().error,
                        cx,
                    )
                });
                return;
            }
            if path.extension().is_none() {
                path.set_extension("m3u8");
            }
            let title = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let result = cx
                .background_executor()
                .spawn(async move {
                    if !m3u(&path) {
                        return Err(t("请使用 .m3u 或 .m3u8 扩展名", "Use the .m3u or .m3u8 extension"));
                    }
                    write_m3u(&path, &tracks).map_err(|_| t("歌单导出失败，请检查保存位置", "Export failed. Check the destination folder."))?;
                    Ok(tracks.len())
                })
                .await;
            let _ = weak.update(cx, |s, cx| match result {
                Ok(count) => s.show_toast(
                    crate::ui_format!("已导出 {} · {title}", "Exported {} · {title}", crate::i18n::tracks(count)),
                    s.palette().accent,
                    cx,
                ),
                Err(e) => s.show_toast(e, s.palette().error, cx),
            });
        })
        .detach();
    }

    pub(super) fn playlist_cover(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let prompt = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t("选择歌单封面", "Choose playlist artwork").into()),
        });
        cx.spawn_in(window, async move |weak, cx| {
            let Ok(Ok(Some(paths))) = prompt.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let result = cx
                .background_executor()
                .spawn(async move { save_cover(path) })
                .await;
            let _ = weak.update(cx, |s, cx| {
                if let Some(e) = s.playlist_manager.as_mut().and_then(|m| m.editor.as_mut()) {
                    if let Some(path) = result {
                        e.cover = Some(path);
                        cx.notify();
                    } else {
                        s.show_toast(
                            t("封面无法读取或保存，请选择 32 MB 以内的图片", "Can’t read or save this image. Choose a file up to 32 MB."),
                            s.palette().error,
                            cx,
                        );
                    }
                }
            });
        })
        .detach();
    }
}

fn save_cover(path: PathBuf) -> Option<PathBuf> {
    use sha2::{Digest, Sha256};
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > LIMIT {
        return None;
    }
    let dir = crate::state::app_profile_dir()?.join("playlist-covers");
    std::fs::create_dir_all(&dir).ok()?;
    let dest = dir.join(format!("{:x}.png", Sha256::digest(&bytes)));
    if !dest.is_file() {
        let thumb = image::load_from_memory(&bytes).ok()?.thumbnail(512, 512);
        let mut tmp = tempfile::NamedTempFile::new_in(dir).ok()?;
        thumb.write_to(&mut tmp, image::ImageFormat::Png).ok()?;
        tmp.persist(&dest).ok()?;
    }
    Some(dest)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn playlist_utf8_roundtrip_preserves_cues_and_provider_order() {
        let dir = tempfile::tempdir().unwrap();
        let audio = dir.path().join("月光.flac");
        for ext in ["m3u", "m3u8"] {
            let path = dir.path().join(format!("歌单.{ext}"));
            let tracks = vec![
                QueueTrack::Local(audio.clone(), Some(0.)),
                QueueTrack::Online(crate::catalog::fixture("qq", "23", "ため息", "花", 184.)),
                QueueTrack::Local(audio.clone(), Some(7.25)),
            ];
            write_m3u(&path, &tracks).unwrap();
            let rows = read_m3u(&path).unwrap();
            assert!(
                matches!(&rows[..],[QueueTrack::Local(a,Some(t)),QueueTrack::Online(s),QueueTrack::Local(b,Some(u))] if a==b && *t==0. && *u==7.25 && s.id=="23" && s.title=="ため息")
            );
            std::fs::write(
                &path,
                "\u{feff}#EXTM3U\n#EXTINF:0,月光\n月光.flac\nhttps://example.com/song\n月光.flac",
            )
            .unwrap();
            let rows = read_m3u(&path).unwrap();
            assert!(
                matches!(&rows[..],[QueueTrack::Local(a,None),QueueTrack::Local(b,None)] if a==&audio && a==b)
            );
        }
    }
}

//! Download to a hidden staging directory on the target volume. The scanner
//! only sees complete recordings. Existing music and sidecars are never replaced.
use super::*;
use crate::downloads::{Completion, Folder, Naming, Output};
use crate::offline::{receipt_path, single_identity, write_receipt};
use forma_library::{AlbumEntry, AlbumManifest};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, Read, Write};
use std::path::Path;
use tempfile::{TempDir, TempPath};

mod transfer;
pub(super) use transfer::run;
#[cfg(test)]
mod loopback;
#[cfg(test)]
mod tests;

const FORMATS: &[&str] = &["flac", "wav", "mp3", "m4a", "aac", "ogg", "opus", "alac"];
const COLLISION: &str = "目标文件已存在，已保留原文件";
const INVALID_ALBUM: &str = "现有专辑与在线曲目不一致，已保留原文件";
const MANIFEST: &str = "forma-album.json";
const PREVIEW: &str = "平台仅提供试听，已跳过";
const INVALID_AUDIO: &str = "音频无法读取或不完整";

// Transfer and queue states can survive a language change or an app restart.
// Keep the stored values, track names, and the on-disk folder names unchanged.
pub(crate) fn transfer_message(value: &str) -> &str {
    if !crate::i18n::wide() {
        return value;
    }
    let en = match value {
        "正在校验续传进度" => "Checking saved progress",
        "正在获取音频" => "Fetching audio",
        "续传中" => "Resuming",
        "重新下载中" => "Restarting",
        "下载中" => "Downloading",
        "正在获取附加信息" => "Fetching metadata",
        "正在校验音频" => "Verifying audio",
        "正在校验音频与歌词" => "Verifying audio and lyrics",
        "正在获取专辑信息" => "Fetching album details",
        "在线服务已断开，请重试" => "Service disconnected. Try again.",
        "请先重新添加任务原来的曲库目录" => "Add the original library folder again.",
        "请先添加歌曲所属的音乐源" => "Add this track’s source first.",
        "该平台正在退出登录" => "Signing out of this service",
        "下载记录无法读取，已保留原文件" => "Couldn’t read the queue. The original file was kept.",
        "下载记录未保存，请检查配置目录和剩余空间" => "Couldn’t save the queue. Check the settings folder and free space.",
        "下载记录过大，请先清理已完成任务" | "下载记录已满，请先清理已完成任务" => "The queue is full. Clear completed tasks first.",
        "歌曲、专辑编号或曲库路径无效" | "音源、曲目或曲库路径无效" => "Invalid track, album, source or library path.",
        "下载设置无效" => "Invalid download settings.",
        "该任务已在队列中" => "Already queued.",
        "任务已停止" => "Stopped",
        "下载任务中断，请重试" => "Download interrupted. Try again.",
        "所选音质暂不可用" => "Selected quality unavailable.",
        "获取音频超时" => "Audio request timed out.",
        "音频格式暂不支持" => "Unsupported audio format.",
        "获取专辑信息超时" | "获取专辑曲目超时" => "Album request timed out.",
        "专辑信息不匹配" => "Album details don’t match.",
        "未取得完整专辑曲目列表" => "The album track list is incomplete.",
        "专辑曲目编号无效" => "Invalid album track ID.",
        "专辑曲目来源不一致或编号重复" => "Album tracks have inconsistent sources or duplicate IDs.",
        "该专辑仅提供试听，暂无完整音轨可下载" => "This album only offers previews. No full tracks are available.",
        COLLISION => "File already exists. The original was kept.",
        INVALID_ALBUM => "Album tracks don’t match. Existing files were kept.",
        PREVIEW => "Skipped a preview-only track.",
        INVALID_AUDIO => "Audio is unreadable or incomplete.",
        "无法写入曲库，请检查目录权限和文件占用" => "Can’t write to the library. Check permissions and open files.",
        "下载磁盘空间不足" => "Not enough disk space to download.",
        "无法读写曲库，请检查目录和磁盘空间" => "Can’t access the library. Check the folder and free space.",
        "文件模板无效" => "Invalid filename template.",
        "无效的音源或曲目编号" => "Invalid source or track ID.",
        "音频传输中断，请重试" => "Transfer interrupted. Try again.",
        "下载超时，请重试" => "Download timed out. Try again.",
        "专辑信息过大" => "Album metadata is too large.",
        "请求超时" => "Request timed out",
        "无法连接平台" => "Can’t connect to the service",
        "平台响应格式异常" => "Unexpected response format",
        "请求频繁，请稍后重试" => "Too many requests. Try again later.",
        "平台暂未允许访问" => "Access denied by the service",
        "网络请求失败" => "Network request failed",
        "平台未接受请求" => "Request declined by the service",
        "平台返回异常" => "Invalid response from the service",
        "平台暂无可播放版本" => "No playable version available",
        "该版本需要会员权限" => "Subscription required for this version",
        "请先登录该平台" => "Sign in to this service first",
        "暂无可用的音源插件" => "No source plugin available",
        "正在迁移缓存" => "Moving cache",
        "服务暂不可用" => "Service temporarily unavailable",
        _ => return value,
    };
    crate::i18n::text("", en)
}


fn disk(e: io::Error) -> String {
    match e.kind() {
        io::ErrorKind::AlreadyExists => COLLISION,
        io::ErrorKind::PermissionDenied => "无法写入曲库，请检查目录权限和文件占用",
        io::ErrorKind::StorageFull => "下载磁盘空间不足",
        _ => "无法读写曲库，请检查目录和磁盘空间",
    }
    .into()
}

fn preview(path: &Path) -> bool {
    path.file_stem()
        .is_some_and(|s| s.to_string_lossy().ends_with("-preview"))
}

fn extension(path: &Path) -> Result<String, String> {
    if preview(path) {
        return Err(PREVIEW.into());
    }
    path.extension()
        .and_then(|x| x.to_str())
        .map(str::to_ascii_lowercase)
        .filter(|ext| FORMATS.contains(&ext.as_str()))
        .ok_or_else(|| "音频格式暂不支持".into())
}

fn clean(text: &str, max: usize) -> String {
    let stem: String = text
        .trim()
        .chars()
        .take(max)
        .map(|c| {
            if c.is_control() || r#"<>:"/\|?*"#.contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    stem.trim_matches([' ', '.']).to_string()
}

fn safe_part(value: &str, fallback: &str, len: usize) -> String {
    let mut name = clean(value, len);
    if name.is_empty() {
        name = fallback.into();
    }
    if reserved_name(&name) {
        name.insert(0, '_');
    }
    name
}

fn output_dir(root: &Path, song: &OnlineSong, output: &Output) -> Result<PathBuf, String> {
    let mut dir = download_root(root, &song.provider, "单曲");
    ensure_plain(&dir)?;
    if !output.valid() {
        return Err("文件模板无效".into());
    }
    if let Some(template) = &output.template {
        if let Some((path, _)) = template.rsplit_once('/') {
            for part in path.split('/') {
                let expanded =
                    crate::downloads::expand_part(part, Some(song)).ok_or("文件模板无效")?;
                dir.push(safe_part(&expanded, "未知", 36));
                ensure_plain(&dir)?;
            }
        }
    } else if output.folder != Folder::Flat {
        dir.push(safe_part(&song.artist, "未知歌手", 36));
        ensure_plain(&dir)?;
        if output.folder == Folder::ArtistAlbum {
            dir.push(safe_part(&song.album, "未知专辑", 36));
            ensure_plain(&dir)?;
        }
    }
    Ok(dir)
}

fn ensure_plain(dir: &Path) -> Result<(), String> {
    match dir.symlink_metadata() {
        Ok(meta) => {
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if meta.file_attributes() & 0x400 != 0 {
                    return Err(COLLISION.into());
                }
            }
            if !meta.is_dir() || meta.is_symlink() {
                return Err(COLLISION.into());
            }
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(disk(e)),
    }
    Ok(())
}

fn file_stem(song: &OnlineSong, output: &Output) -> String {
    if let Some(template) = &output.template
        && let Some(stem) = template.rsplit('/').next()
        && let Some(expanded) = crate::downloads::expand_part(stem, Some(song))
    {
        return safe_part(&expanded, "曲目", 96);
    }
    let naming = output.naming;
    let artist = clean(&song.artist, 40);
    let title = clean(&song.title, 65);
    let mut base = match naming {
        Naming::ArtistTitleId => format!("{artist} - {title} [{}]", clean(&song.id, 32)),
        Naming::Title => title,
        _ if artist.is_empty() => title,
        Naming::TitleArtist => format!("{title} - {artist}"),
        Naming::Classic => format!("{artist} - {title}"),
    };
    if base.is_empty() {
        base = "曲目".into();
    }
    if reserved_name(&base) {
        base.insert(0, '_');
    }
    safe_part(&base, "曲目", 110)
}

fn staging(root: &Path) -> Result<TempDir, String> {
    fs::create_dir_all(root).map_err(disk)?;
    tempfile::Builder::new()
        .prefix(".forma-")
        .tempdir_in(root)
        .map_err(disk)
}

fn compatible(path: &Path, song: &OnlineSong) -> bool {
    forma_audio::probe(path).is_ok_and(|probe| {
        probe.spec.sample_rate > 0
            && probe.spec.channels > 0
            && (song.duration <= 0.
                || probe.duration <= 0.
                || (song.duration - probe.duration).abs() <= (song.duration * 0.035).max(2.))
    })
}

fn prepare_file(
    from: &Path,
    to: &Path,
    song: &OnlineSong,
    cover: Option<&[u8]>,
    lyrics: Option<&str>,
    single: bool,
    output: Output,
) -> Result<u64, String> {
    fs::copy(from, to).map_err(disk)?;
    if !compatible(to, song) {
        return Err(INVALID_AUDIO.into());
    }
    let cover = cover.filter(|_| output.cover);
    let embedded = output.tags
        && forma_library::embed_track_metadata(
            to,
            Some(&song.title),
            Some(&song.artist),
            Some(&song.album),
            cover,
        )
        .is_ok();
    if !compatible(to, song) {
        return Err(INVALID_AUDIO.into());
    }
    if single
        && !embedded
        && let Some(bytes) = cover
        && let Ok(image) = image::load_from_memory(bytes)
    {
        let _ = image.to_rgb8().save(to.with_extension("jpg"));
    }
    if let Some(text) = lyrics.filter(|l| output.lyrics && !l.trim().is_empty()) {
        fs::write(to.with_extension("lrc"), text).map_err(disk)?;
    }
    Ok(to.metadata().map_err(disk)?.len())
}

// Publish sidecars before their audio file. Revert only files created by this
// transaction if another writer took the destination during preparation.
fn publish_files(
    dir: &Path,
    dest: &Path,
    finish: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    let mut paths = fs::read_dir(dir)
        .map_err(disk)?
        .map(|e| e.map(|f| f.path()))
        .collect::<Result<Vec<_>, _>>()
        .map_err(disk)?;
    paths.sort_by_key(|p| extension(p).is_ok());
    let mut moved = Vec::new();
    let result = (|| {
        for src in paths {
            let dst = dest.join(src.file_name().ok_or(COLLISION)?);
            let temp = TempPath::try_from_path(&src).map_err(disk)?;
            temp.persist_noclobber(&dst).map_err(|e| disk(e.error))?;
            moved.push((src, dst));
        }
        finish()
    })();
    if result.is_err() {
        for (src, dst) in moved.into_iter().rev() {
            let _ = fs::rename(dst, src);
        }
    }
    result
}

struct Single {
    stage: Option<TempDir>,
    dir: PathBuf,
    result: Completion,
}

impl Single {
    fn publish(self) -> Result<Completion, String> {
        if let Some(stage) = self.stage {
            publish_files(stage.path(), &self.dir, || Ok(()))?;
        }
        Ok(self.result)
    }
}

fn free_stem(path: &Path) -> bool {
    !FORMATS
        .iter()
        .copied()
        .chain(["lrc", "jpg", "png", "jpeg", "webp"])
        .any(|ext| path.with_extension(ext).symlink_metadata().is_ok())
        && receipt_path(path).symlink_metadata().is_err()
}

#[cfg(test)]
fn stage_single(
    library: &Path,
    song: &OnlineSong,
    source: &Path,
    quality: Quality,
    cover: Option<&[u8]>,
    lyrics: Option<&str>,
) -> Result<Single, String> {
    stage_single_with(
        library,
        song,
        source,
        quality,
        cover,
        lyrics,
        Output::default(),
    )
}

fn stage_single_with(
    library: &Path,
    song: &OnlineSong,
    source: &Path,
    quality: Quality,
    cover: Option<&[u8]>,
    lyrics: Option<&str>,
    output: Output,
) -> Result<Single, String> {
    if !valid_online_id(&song.provider, &song.id) {
        return Err("无效的音源或曲目编号".into());
    }
    let ext = extension(source)?;
    let dir = output_dir(library, song, &output)?;
    let stem = file_stem(song, &output);
    for i in 1..=4096 {
        let name = if i == 1 {
            format!("{stem}.{ext}")
        } else {
            format!("{stem} ({i}).{ext}")
        };
        let dest = dir.join(&name);
        if let Some((id, q)) = single_identity(&dest, &song.provider)
            && id == song.id
            && q >= quality
            && compatible(&dest, song)
        {
            return Ok(Single {
                dir,
                stage: None,
                result: Completion {
                    count: 1,
                    quality: Some(q),
                    bytes: dest.metadata().map_err(disk)?.len(),
                    ..Default::default()
                },
            });
        }
        if !free_stem(&dest) {
            continue;
        }
        let stage = staging(&dir)?;
        let local = stage.path().join(&name);
        let bytes = prepare_file(source, &local, song, cover, lyrics, true, output)?;
        write_receipt(&local, &song.provider, &song.id, quality).map_err(disk)?;
        return Ok(Single {
            dir,
            stage: Some(stage),
            result: Completion {
                count: 1,
                bytes,
                quality: Some(quality),
                ..Default::default()
            },
        });
    }
    Err(COLLISION.into())
}

fn manifest_bytes(dir: &Path) -> Result<Vec<u8>, String> {
    let file = fs::File::open(dir.join(MANIFEST)).map_err(|_| INVALID_ALBUM)?;
    let mut buf = vec![];
    const MAX: u64 = 8 * 1024 * 1024;
    file.take(MAX + 1).read_to_end(&mut buf).map_err(disk)?;
    if buf.len() > MAX as usize {
        return Err(INVALID_ALBUM.into());
    }
    Ok(buf)
}

fn read_existing(
    dir: &Path,
    id: &str,
    songs: &[OnlineSong],
) -> Result<HashMap<String, AlbumEntry>, String> {
    if !dir.exists() {
        return Ok(HashMap::new());
    }
    let manifest: AlbumManifest =
        serde_json::from_slice(&manifest_bytes(dir)?).map_err(|_| INVALID_ALBUM)?;
    if manifest.id != id || dir.is_symlink() {
        return Err(INVALID_ALBUM.into());
    }
    let wanted: HashMap<_, _> = songs.iter().map(|s| (s.id.as_str(), s)).collect();
    let mut seen = HashSet::new();
    let mut files = HashSet::new();
    let mut entries = HashMap::new();
    for e in manifest.tracks {
        let song = wanted.get(e.id.as_str()).ok_or(INVALID_ALBUM)?;
        if !seen.insert(e.id.clone())
            || !files.insert(e.file.to_lowercase())
            || e.file.starts_with('.')
            || e.file.contains(['/', '\\', ':'])
            || reserved_name(&e.file)
            || extension(Path::new(&e.file)).is_err()
        {
            return Err(INVALID_ALBUM.into());
        }
        let path = dir.join(&e.file);
        if path.is_symlink() {
            return Err(INVALID_ALBUM.into());
        }
        if path.try_exists().map_err(disk)? {
            if !compatible(&path, song)
                || (receipt_path(&path).try_exists().map_err(disk)?
                    && single_identity(&path, &song.provider).is_none_or(|(id, _)| id != song.id))
            {
                // A changed receipt may indicate a user edit. Do not adopt
                // or replace it. Only missing audio is automatically repaired.
                return Err(INVALID_ALBUM.into());
            }
            entries.insert(e.id.clone(), e);
        }
    }
    Ok(entries)
}

async fn wait_for_audio(
    input: &AudioInput,
    mut report: impl FnMut(u64, Option<u64>),
) -> Result<(), String> {
    let Some(data) = &input.download else {
        let n = input.path.metadata().map_err(disk)?.len();
        if n == 0 {
            return Err(INVALID_AUDIO.into());
        }
        report(n, Some(n));
        return Ok(());
    };
    let total = data
        .reader(Default::default())
        .content_len()
        .filter(|n| *n > 0);
    let mut last = None;
    let mut changed = tokio::time::Instant::now();
    let mut last_report = changed;
    loop {
        let (n, done, error) = data.progress();
        if error.is_some() {
            return Err("音频传输中断，请重试".into());
        }
        // A stalled connection must retire its old speed without extending
        // the timeout. Do not emit progress on every idle 200 ms poll.
        let now = tokio::time::Instant::now();
        if last != Some(n) || now.duration_since(last_report) >= Duration::from_secs(1) {
            if last != Some(n) {
                changed = now;
                last = Some(n);
            }
            report(n, total);
            last_report = now;
        }
        if done {
            return if n > 0
                && total.is_none_or(|len| n == len)
                && input.path.metadata().is_ok_and(|m| m.len() == n)
            {
                Ok(())
            } else {
                Err(INVALID_AUDIO.into())
            };
        }
        if changed.elapsed() > Duration::from_secs(40) {
            return Err("下载超时，请重试".into());
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

fn publish_album(
    dest: &Path,
    stage: TempDir,
    original: Option<&[u8]>,
    manifest: &AlbumManifest,
) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(manifest).map_err(|_| INVALID_ALBUM)?;
    if bytes.len() > 8 * 1024 * 1024 {
        return Err("专辑信息过大".into());
    }
    let Some(before) = original else {
        if dest.try_exists().map_err(disk)? {
            return Err(COLLISION.into());
        }
        fs::write(stage.path().join(MANIFEST), bytes).map_err(disk)?;
        return fs::rename(stage.path(), dest).map_err(disk);
    };
    let unchanged =
        || !dest.is_symlink() && manifest_bytes(dest).is_ok_and(|current| current == before);
    if !unchanged() {
        return Err(INVALID_ALBUM.into());
    }
    let mut tmp = tempfile::NamedTempFile::new_in(dest).map_err(disk)?;
    tmp.write_all(&bytes).map_err(disk)?;
    tmp.as_file().sync_all().map_err(disk)?;
    publish_files(stage.path(), dest, || {
        if !unchanged() {
            return Err(INVALID_ALBUM.into());
        }
        tmp.persist(dest.join(MANIFEST))
            .map_err(|e| disk(e.error))?;
        Ok(())
    })
}

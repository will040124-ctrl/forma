//! User-selected LX playback extensions. Account sessions belong to native
//! providers. Scripts receive track metadata and a bounded HTTP bridge only.
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};

use crate::netease::Evt;
use folia_omni::Omni;
use folia_omni::lx::{CustomSource, SourceError};

#[derive(Clone)]
pub enum Command {
    Import(PathBuf),
    Enable {
        id: String,
        enabled: bool,
    },
    Remove(String),
    Move {
        id: String,
        index: usize,
    },
    Probe {
        id: String,
        song: crate::netease::OnlineSong,
        quality: crate::netease::Quality,
    },
    List,
}

#[derive(Clone, Default)]
pub struct Snapshot {
    pub plugins: Vec<Plugin>,
    pub message: Option<String>,
}

#[derive(Clone, Default)]
pub struct Plugin {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub detail: String,
}

const INVALID_FILE: &str = "请选择本机上的 .js 文件";
const UNSUPPORTED: &str = "此插件没有提供当前平台可用的播放地址";

fn error_text(error: SourceError) -> &'static str {
    match error {
        SourceError::Duplicate => "这个插件已经添加过了",
        SourceError::Header => "未找到有效的 LX 插件头",
        SourceError::Timeout => "插件启动超时",
        SourceError::Limit | SourceError::Memory => "插件超出资源限制，最多可添加 32 个插件",
        SourceError::NotFound => "这个插件已移除",
        SourceError::Io(_) => "无法读写插件文件，请检查文件和目录权限",
        SourceError::Store(_) => "无法读写插件配置，请检查配置目录",
        SourceError::NotConfigured => "本机插件目录不可用",
        _ => "插件启动失败，请检查文件是否完整并兼容 LX 接口",
    }
}

fn local_path(path: &Path) -> bool {
    if !path.is_absolute() {
        return false;
    }
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        // Reject network shares, device namespaces and alternate streams.
        if !matches!(
            path.components().next(),
            Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
        ) || path
            .components()
            .any(|c| matches!(c, Component::Normal(name) if name.to_string_lossy().contains(':')))
        {
            return false;
        }
    }
    true
}

fn check_script(path: &Path) -> Result<(), &'static str> {
    if !local_path(path)
        || !path
            .extension()
            .is_some_and(|x| x.eq_ignore_ascii_case("js"))
    {
        return Err(INVALID_FILE);
    }
    let metadata = path.symlink_metadata().map_err(|_| "找不到所选插件文件")?;
    if !metadata.file_type().is_file() || !path.canonicalize().is_ok_and(|p| local_path(&p)) {
        return Err(INVALID_FILE);
    }
    if metadata.len() > 2 * 1024 * 1024 {
        return Err("插件文件不能超过 2 MB");
    }
    Ok(())
}

// Only these native adapters implement Provider::lx_music_info. Match the
// action and quality filter used by Omni's audio router, not arbitrary labels
// declared in the JS header.
fn targets(source: &CustomSource) -> Vec<&'static str> {
    [("wy", "网易云"), ("kg", "酷狗"), ("tx", "QQ 音乐")]
        .into_iter()
        .filter_map(|(id, name)| {
            let platform = source.sources.get(id)?;
            (platform.actions.iter().any(|a| a == "musicUrl")
                && platform
                    .qualitys
                    .iter()
                    .any(|q| folia_omni::lx::quality_level(q).is_some()))
            .then_some(name)
        })
        .collect()
}

fn label(text: &str, limit: usize) -> String {
    text.chars()
        .filter(|c| {
            !c.is_control() && !matches!(*c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        .take(limit)
        .collect::<String>()
        .trim()
        .to_owned()
}

fn snapshot(omni: &Omni, message: Option<&str>) -> Snapshot {
    let settings = omni.custom_sources();
    let plugins = settings
        .scripts
        .into_iter()
        .map(|s| {
            let platforms = targets(&s);
            let mut detail = Vec::new();
            let version = label(&s.metadata.version, 16);
            if !version.is_empty() {
                detail.push(version);
            }
            detail.push(if platforms.is_empty() {
                "暂无兼容平台".to_owned()
            } else {
                platforms.join(" / ")
            });
            let name = label(&s.metadata.name, 28);
            Plugin {
                enabled: settings.enabled.contains(&s.id),
                id: s.id,
                name: if name.is_empty() {
                    "未命名插件".into()
                } else {
                    name
                },
                detail: detail.join(" · "),
            }
        })
        .collect();
    Snapshot {
        plugins,
        message: message.map(str::to_owned),
    }
}

fn apply(omni: &Omni, command: Command) -> Result<Option<&'static str>, &'static str> {
    let message = match command {
        Command::List => return Ok(None),
        Command::Import(path) => {
            check_script(&path)?;
            // Omni validates the header, runs initialization on an isolated
            // worker, copies the script by SHA-256 and leaves it disabled.
            let settings = omni.import_source(&path).map_err(error_text)?;
            if settings
                .scripts
                .last()
                .is_some_and(|s| targets(s).is_empty())
            {
                "已导入，插件暂不支持当前平台"
            } else {
                "已导入，请启用需要使用的插件"
            }
        }
        Command::Enable { id, enabled } => {
            if enabled
                && omni
                    .custom_sources()
                    .scripts
                    .iter()
                    .any(|s| s.id == id && targets(s).is_empty())
            {
                return Err(UNSUPPORTED);
            }
            omni.enable_source(&id, enabled).map_err(error_text)?;
            if enabled {
                "插件已启用，下次播放时生效"
            } else {
                "插件已停用"
            }
        }
        Command::Move { id, index } => {
            omni.move_source(&id, index).map_err(error_text)?;
            "已更新解析顺序"
        }
        Command::Probe { .. } => return Err("请在插件线程中测试"),
        Command::Remove(id) => {
            omni.remove_source(&id).map_err(error_text)?;
            "插件已移除，原始文件已保留"
        }
    };
    Ok(Some(message))
}

fn restore(omni: &Omni, dir: PathBuf) -> Result<Option<&'static str>, &'static str> {
    if !local_path(&dir) {
        return Err("本机配置目录不可用，插件已停用");
    }
    let store = folia_store::Store::at(&dir);
    match omni.restore_sources(store, dir) {
        Ok(_) => Ok(None),
        // A single damaged script must not prevent removal or disablement.
        Err(_) if !omni.custom_sources().scripts.is_empty() => {
            Ok(Some("部分插件未能启动，请停用后重新启用或移除"))
        }
        // Do not overwrite an unreadable registry with a blank list.
        Err(error) => Err(error_text(error)),
    }
}

fn probe(
    omni: &Omni,
    id: &str,
    song: &crate::netease::OnlineSong,
    quality: crate::netease::Quality,
) -> String {
    let settings = omni.custom_sources();
    let Some(plugin) = settings.scripts.iter().find(|p| p.id == id) else {
        return "插件已移除".into();
    };
    if !settings.enabled.contains(&plugin.id) {
        return "插件尚未启用".into();
    }
    let platform = crate::catalog::short(&song.provider);
    if !targets(plugin).contains(&platform) {
        return format!("此插件暂不支持{platform}");
    }
    let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        return "测试线程不可用".into();
    };
    let start = std::time::Instant::now();
    let result = runtime.block_on(async {
        tokio::time::timeout(
            std::time::Duration::from_secs(8),
            omni.probe_custom_source(id, &song.as_track(), quality),
        )
        .await
    });
    let text = match result {
        Err(_) => "请求超时".to_owned(),
        Ok(Ok(level)) => format!("解析成功 · {}", crate::catalog::quality_name(level)),
        Ok(Err(_)) => "未获得有效地址，请检查插件或切换音质".to_owned(),
    };
    format!(
        "{} · {} · {} · {} ms",
        label(&plugin.metadata.name, 18),
        platform,
        text,
        start.elapsed().as_millis()
    )
}

/// Serialize all mutations on a dedicated thread. Initializing user code
/// must not hold up sign-in, search, the GPUI thread or the audio worker.
pub fn start(omni: Arc<Omni>, dir: PathBuf, events: mpsc::Sender<Evt>) -> mpsc::Sender<Command> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut restored = restore(&omni, dir);
        let notify = |message| events.send(Evt::Plugins(snapshot(&omni, message))).is_ok();
        if !notify(restored.unwrap_or_else(Some)) {
            return;
        }
        for command in rx {
            if let Command::Probe { id, song, quality } = command {
                let detail = if let Err(error) = restored {
                    error.to_owned()
                } else {
                    probe(&omni, &id, &song, quality)
                };
                if events
                    .send(Evt::Plugins(snapshot(&omni, Some(&detail))))
                    .is_err()
                {
                    break;
                }
                continue;
            }
            let message = match restored {
                Err(error) => Some(error),
                Ok(warning) => {
                    let result = apply(&omni, command);
                    if warning.is_some() && omni.custom_sources().enabled.is_empty() {
                        restored = Ok(None);
                    }
                    result.unwrap_or_else(Some).or(restored.ok().flatten())
                }
            };
            if !notify(message) {
                break;
            }
        }
    });
    tx
}

#[cfg(test)]
mod tests {
    use super::*;
    use folia_core::{AudioQuality, OnlineId, Track};
    use std::time::Duration;

    // This fixture only resolves a string. No media, account, Internet
    // connection or external JavaScript file is needed.
    const DEMO: &str = r#"/**
 * @name 离线样本
 * @version 1.2
 */
lx.on('request', async ({source, info}) => {
    if (source !== 'wy' || info.type !== '128k') throw new Error('unsupported');
    return 'https://example.invalid/' + info.musicInfo.songmid + '.mp3';
});
lx.send('inited', {sources: {wy: {type:'music',actions:['musicUrl'],qualitys:['128k']}}});
"#;
    fn hub(dir: &Path) -> Arc<Omni> {
        Arc::new(Omni::new(dir.join("cache"), "forma-lx-offline-test".into()).unwrap())
    }
    fn receive(rx: &mpsc::Receiver<Evt>) -> Snapshot {
        match rx.recv_timeout(Duration::from_secs(15)).unwrap() {
            Evt::Plugins(snapshot) => snapshot,
            _ => panic!("unexpected event"),
        }
    }
    #[test]
    fn lifecycle_persists_and_uses_an_enabled_script_for_track_resolution() {
        let tmp = tempfile::tempdir().unwrap();
        let original = tmp.path().join("offline.JS");
        let dir = tmp.path().join("profile");
        std::fs::write(&original, DEMO).unwrap();
        let (events, rx) = mpsc::channel();
        let tx = start(hub(tmp.path()), dir.clone(), events);
        assert!(receive(&rx).plugins.is_empty());
        tx.send(Command::Import(original.clone())).unwrap();
        let list = receive(&rx);
        assert_eq!(list.plugins.len(), 1, "{:?}", list.message);
        let plugin = &list.plugins[0];
        assert_eq!(plugin.name, "离线样本");
        assert!(plugin.detail.contains("网易云"));
        assert!(!plugin.enabled);
        let id = plugin.id.clone();
        tx.send(Command::Import(original.clone())).unwrap();
        let duplicate = receive(&rx);
        assert_eq!(duplicate.plugins.len(), 1);
        assert_eq!(
            duplicate.message.as_deref(),
            Some(error_text(SourceError::Duplicate))
        );
        tx.send(Command::Enable {
            id: id.clone(),
            enabled: true,
        })
        .unwrap();
        assert!(receive(&rx).plugins[0].enabled);
        drop(tx);
        assert!(matches!(
            rx.recv_timeout(Duration::from_secs(3)),
            Err(mpsc::RecvTimeoutError::Disconnected)
        ));

        let omni = hub(tmp.path());
        restore(&omni, dir.clone()).unwrap();
        assert!(snapshot(&omni, None).plugins[0].enabled);
        // Disable fallback in this isolated test so no regression could
        // accidentally make an outgoing request to a real music provider.
        omni.set_custom_source_only(true).unwrap();
        let track = Track {
            online: Some(OnlineId {
                provider: "netease".into(),
                id: "345".into(),
            }),
            ..Default::default()
        };
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let resolve =
            || runtime.block_on(omni.resolve_audio_source(&track, AudioQuality::Standard));
        assert_eq!(resolve().unwrap().url, "https://example.invalid/345.mp3");
        apply(
            &omni,
            Command::Enable {
                id: id.clone(),
                enabled: false,
            },
        )
        .unwrap();
        assert!(resolve().is_err());
        apply(&omni, Command::Remove(id.clone())).unwrap();
        assert!(omni.custom_sources().scripts.is_empty());
        assert!(!dir.join("sources").join(format!("{id}.js")).exists());
        assert_eq!(std::fs::read_to_string(original).unwrap(), DEMO);
    }

    #[test]
    fn plugin_probe_is_scoped_respects_priority_and_never_exposes_urls() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("profile");
        let sample = tmp.path().join("sample.js");
        let (events, rx) = mpsc::channel();
        let omni = hub(tmp.path());
        let tx = start(omni.clone(), dir.clone(), events);
        receive(&rx);
        std::fs::write(&sample, DEMO).unwrap();
        tx.send(Command::Import(sample.clone())).unwrap();
        let first = receive(&rx).plugins[0].id.clone();
        std::fs::write(
            &sample,
            DEMO.replace("离线样本", "第二份")
                .replace("example.invalid", "other.invalid"),
        )
        .unwrap();
        tx.send(Command::Import(sample)).unwrap();
        let second = receive(&rx).plugins[1].id.clone();
        let check = |id: &String| {
            tx.send(Command::Probe {
                id: id.clone(),
                song: crate::catalog::fixture("netease", "345", "和音", "水", 181.),
                quality: AudioQuality::Standard,
            })
            .unwrap();
            receive(&rx).message.unwrap()
        };
        assert!(check(&second).contains("尚未启用"));
        for id in [&first, &second] {
            tx.send(Command::Enable {
                id: id.clone(),
                enabled: true,
            })
            .unwrap();
            receive(&rx);
        }
        let report = check(&second);
        assert!(
            report.contains("第二份")
                && report.contains("解析成功")
                && report.contains(" ms")
                && !report.contains("invalid"),
            "{report}"
        );
        tx.send(Command::Move {
            id: second.clone(),
            index: 0,
        })
        .unwrap();
        assert_eq!(receive(&rx).plugins[0].id, second);
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        omni.set_custom_source_only(true).unwrap();
        let track = Track {
            online: Some(OnlineId {
                provider: "netease".into(),
                id: "345".into(),
            }),
            ..Default::default()
        };
        assert_eq!(
            runtime
                .block_on(omni.resolve_audio_source(&track, AudioQuality::Standard))
                .unwrap()
                .url,
            "https://other.invalid/345.mp3"
        );
        let reload = hub(tmp.path());
        restore(&reload, dir).unwrap();
        assert_eq!(reload.custom_sources().scripts[0].id, second);
    }

    #[test]
    fn unavailable_store_rejects_mutations_instead_of_writing_to_the_working_directory() {
        let tmp = tempfile::tempdir().unwrap();
        let original = tmp.path().join("sample.js");
        std::fs::write(&original, DEMO).unwrap();
        for dir in [PathBuf::new(), tmp.path().join("bad")] {
            if !dir.as_os_str().is_empty() {
                std::fs::create_dir_all(&dir).unwrap();
                std::fs::write(dir.join("sources.toml"), "broken").unwrap();
            }
            let (events, rx) = mpsc::channel();
            let tx = start(hub(tmp.path()), dir.clone(), events);
            let failure = receive(&rx).message.unwrap();
            for command in [Command::Import(original.clone()), Command::List] {
                tx.send(command).unwrap();
                let result = receive(&rx);
                assert!(result.plugins.is_empty());
                assert_eq!(result.message.as_deref(), Some(failure.as_str()));
            }
            if !dir.as_os_str().is_empty() {
                assert_eq!(
                    std::fs::read_to_string(dir.join("sources.toml")).unwrap(),
                    "broken"
                );
            }
        }
    }

    #[test]
    fn extension_size_and_capabilities_are_checked() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(check_script(Path::new("relative.js")).is_err());
        let file = tmp.path().join("oversize.js");
        std::fs::File::create(&file)
            .unwrap()
            .set_len(2 * 1024 * 1024 + 1)
            .unwrap();
        assert!(check_script(&file).is_err());
        let unsupported = tmp.path().join("unsupported.js");
        std::fs::write(&unsupported, DEMO.replace("wy:", "kw:")).unwrap();
        assert!(check_script(&unsupported.with_extension("txt")).is_err());
        let omni = hub(tmp.path());
        restore(&omni, tmp.path().join("profile")).unwrap();
        apply(&omni, Command::Import(unsupported)).unwrap();
        let id = omni.custom_sources().scripts[0].id.clone();
        assert_eq!(
            apply(&omni, Command::Enable { id, enabled: true }),
            Err(UNSUPPORTED)
        );
        assert!(omni.custom_sources().enabled.is_empty());
    }
}

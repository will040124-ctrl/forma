//! Keep settings.txt readable by earlier releases. Only a complete, supported
//! primary may rotate into the backup, and only after staging the new file.
use super::{Settings, decode_settings};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use tempfile::NamedTempFile;

const MAX_BYTES: u64 = 4 * 1024 * 1024;
const HEADER: &str = "settings_version=1";
const FOOTER: &str = "settings_end=1";

pub(super) enum Notice {
    Recovered,
    ReadOnly,
    Unsupported,
}

impl Notice {
    pub(super) fn message(self) -> &'static str {
        use crate::i18n::text;
        match self {
            Self::Recovered => text("已从备份恢复设置", "Settings restored from backup."),
            Self::ReadOnly => text(
                "无法安全保存设置，本次更改仅临时生效",
                "Settings could not be saved safely. Changes apply only to this session.",
            ),
            Self::Unsupported => text(
                "设置文件版本不兼容，本次更改仅临时生效",
                "Unsupported settings version. Changes apply only to this session.",
            ),
        }
    }
}

fn read(path: &Path) -> io::Result<Option<Vec<u8>>> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(Some(bytes))
}

// Unversioned files can be sparse, use a BOM or CRLF, and omit the last newline.
// A versioned file must have both markers, so a clean line-boundary truncation
// cannot be mistaken for a successful upgrade.
fn inspect(bytes: Option<&[u8]>) -> Result<Option<&str>, Notice> {
    let Some(bytes) = bytes else { return Ok(None) };
    let text = std::str::from_utf8(bytes)
        .map_err(|_| Notice::ReadOnly)?
        .trim_start_matches('\u{feff}');
    let mut fields = 0;
    let mut versioned = false;
    let mut ended = false;
    let mut invalid = text.contains('\0');
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with(['#', ';']) {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            invalid = true;
            continue;
        };
        match key.trim() {
            "settings_version" => {
                if value.trim() != "1" {
                    return Err(Notice::Unsupported);
                }
                invalid |= versioned || fields != 0 || ended;
                versioned = true;
            }
            "settings_end" => {
                invalid |= !versioned || ended || value.trim() != "1";
                ended = true;
            }
            key => {
                invalid |= ended || key.is_empty();
                if matches!(key, "volume" | "desktop_lyrics_font_scale" | "dsp_preamp") {
                    invalid |= !value.trim().parse::<f32>().is_ok_and(f32::is_finite);
                }
                fields += 1;
            }
        }
    }
    if fields == 0 || invalid || versioned != ended {
        return Err(Notice::ReadOnly);
    }
    Ok(Some(text))
}

fn encode(body: &str, previous: &str) -> String {
    let mut output = format!("{HEADER}\n{body}");
    let keys: HashSet<_> = body
        .lines()
        .filter_map(|l| l.split_once('=').map(|p| p.0))
        .collect();
    // Keep unrecognised keys and comments. These optional fields, on the other
    // hand, are deliberately omitted when a user clears their selection.
    for line in previous.lines() {
        let key = line.split_once('=').map_or("", |p| p.0.trim());
        if line.trim().is_empty()
            || keys.contains(key)
            || matches!(
                key,
                "settings_version"
                    | "settings_end"
                    | "device_profiles_v1"
                    | "scene.wall"
                    | "scene.rain"
            )
            || key.strip_prefix("lyric_font.").is_some_and(|id| {
                crate::lyrics_page::LyricStyle::CURATED
                    .iter()
                    .any(|style| style.id() == id)
            })
        {
            continue;
        }
        output.push_str(line);
        output.push('\n');
    }
    output.push_str(FOOTER);
    output.push('\n');
    output
}

struct Files {
    path: PathBuf,
    primary: Option<Vec<u8>>,
    backup: Option<Vec<u8>>,
    recovered: bool,
}

fn stage(dir: &Path, bytes: &[u8]) -> io::Result<NamedTempFile> {
    let mut file = NamedTempFile::new_in(dir)?;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    Ok(file)
}

impl Files {
    fn save(&mut self, body: &str) -> io::Result<()> {
        let current = if self.recovered {
            &self.backup
        } else {
            &self.primary
        };
        let previous = current
            .as_deref()
            .and_then(|b| std::str::from_utf8(b).ok())
            .unwrap_or_default()
            .trim_start_matches('\u{feff}');
        let text = encode(body, previous);
        if self.primary.as_deref() == Some(text.as_bytes()) {
            return Ok(());
        }
        if text.len() as u64 > MAX_BYTES || inspect(Some(text.as_bytes())).is_err() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let backup = self.path.with_extension("txt.bak");
        // A second instance, downgrade or external editor may have changed the
        // files after startup. Don't replace a revision we didn't load.
        if read(&self.path)? != self.primary || read(&backup)? != self.backup {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        let dir = self.path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        fs::create_dir_all(dir)?;
        let next = stage(dir, text.as_bytes())?;
        if !self.recovered
            && let Some(bytes) = &self.primary
            && self.backup != self.primary
        {
            stage(dir, bytes)?.persist(&backup).map_err(|e| e.error)?;
            self.backup.clone_from(&self.primary);
        }
        next.persist(&self.path).map_err(|e| e.error)?;
        self.primary = Some(text.into_bytes());
        self.recovered = false;
        Ok(())
    }
}

struct Request {
    body: String,
    flushed: Option<mpsc::Sender<()>>,
}

pub(super) struct Store(mpsc::Sender<Request>);

impl Store {
    fn start(mut files: Files) -> io::Result<Self> {
        let (tx, rx) = mpsc::channel::<Request>();
        std::thread::Builder::new()
            .name("forma-settings".into())
            .spawn(move || {
                while let Ok(mut request) = rx.recv() {
                    // Collapse volume and EQ drags. A close request bypasses the delay
                    // and acknowledges only after every earlier write has finished.
                    let deadline = Instant::now() + Duration::from_millis(180);
                    while request.flushed.is_none() && Instant::now() < deadline {
                        let Ok(next) =
                            rx.recv_timeout(deadline.saturating_duration_since(Instant::now()))
                        else {
                            break;
                        };
                        request = next;
                    }
                    if let Err(e) = files.save(&request.body) {
                        eprintln!("Could not save settings ({:?})", e.kind());
                    }
                    if let Some(done) = request.flushed {
                        let _ = done.send(());
                    }
                }
            })?;
        Ok(Self(tx))
    }

    pub(super) fn write(&self, body: String, wait: bool) {
        let (flushed, ack) = wait.then(mpsc::channel).unzip();
        if self.0.send(Request { body, flushed }).is_ok()
            && let Some(ack) = ack
        {
            let _ = ack.recv();
        }
    }
}

pub(super) fn load(path: Option<PathBuf>) -> (Settings, Option<Store>, Option<Notice>) {
    let Some(path) = path else {
        return (Settings::default(), None, None);
    };
    let primary = read(&path);
    let backup = read(&path.with_extension("txt.bak"));
    let classify = |bytes: &io::Result<Option<Vec<u8>>>| -> Result<Option<Settings>, Notice> {
        let raw = bytes.as_ref().map_err(|_| Notice::ReadOnly)?;
        inspect(raw.as_deref())?
            .map(|text| decode_settings(text).ok_or(Notice::ReadOnly))
            .transpose()
    };
    let main = classify(&primary);
    let spare = classify(&backup);
    let unsupported =
        matches!(main, Err(Notice::Unsupported)) || matches!(spare, Err(Notice::Unsupported));
    let recovered = !matches!(main, Ok(Some(_))) && matches!(spare, Ok(Some(_)));
    let safe =
        matches!(main, Ok(Some(_))) || recovered || matches!((&main, &spare), (Ok(None), Ok(None)));
    let settings = main
        .ok()
        .flatten()
        .or_else(|| spare.ok().flatten())
        .unwrap_or_default();
    if unsupported {
        return (settings, None, Some(Notice::Unsupported));
    }
    let (Ok(primary), Ok(backup)) = (primary, backup) else {
        return (settings, None, Some(Notice::ReadOnly));
    };
    if !safe {
        return (settings, None, Some(Notice::ReadOnly));
    }
    let files = Files {
        path,
        primary,
        backup,
        recovered,
    };
    match Store::start(files) {
        Ok(store) => (
            settings,
            Some(store),
            recovered.then_some(Notice::Recovered),
        ),
        Err(_) => (settings, None, Some(Notice::ReadOnly)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_upgrade_keeps_original_bytes_and_flushes_only_the_latest_edit() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.txt");
        let backup = dir.path().join("settings.txt.bak");
        let old = "\u{feff}theme=dark\r\nvolume=0.25\r\naudio_device=USB=1\r\ncustom=保留";
        fs::write(&path, old).unwrap();
        let (cfg, store, notice) = load(Some(path.clone()));
        assert!(notice.is_none());
        assert!(!cfg.light);
        assert_eq!(cfg.volume, 0.25);
        assert_eq!(cfg.audio_output.device_id.as_deref(), Some("USB=1"));
        assert_eq!(fs::read_to_string(&path).unwrap(), old);
        let store = store.unwrap();
        let body = "theme=light\nvolume=0.5\naudio_device=USB=1\n";
        store.write(body.into(), true);
        store.write(body.into(), true);
        assert_eq!(fs::read_to_string(&backup).unwrap(), old);
        let first = fs::read_to_string(&path).unwrap();
        assert!(first.contains("custom=保留\n"));
        store.write("theme=dark\nvolume=0.1\n".into(), false);
        store.write("theme=dark\nvolume=0.2\n".into(), true);
        let saved = fs::read_to_string(&path).unwrap();
        assert!(saved.contains("volume=0.2\n"));
        assert_eq!(saved.matches("custom=保留").count(), 1);
        assert_ne!(fs::read_to_string(&backup).unwrap(), saved);
    }

    #[test]
    fn a_missing_or_truncated_primary_never_replaces_the_valid_backup() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.txt");
        let backup = dir.path().join("settings.txt.bak");
        let old = "volume=0.125\n";
        fs::write(&backup, old).unwrap();
        for broken in [
            None,
            Some(b"\xff".as_slice()),
            Some(b"settings_version=1\nvolume=1\n"),
        ] {
            if let Some(bytes) = broken {
                fs::write(&path, bytes).unwrap();
            }
            let (cfg, store, notice) = load(Some(path.clone()));
            assert!(matches!(notice, Some(Notice::Recovered)));
            assert_eq!(cfg.volume, 0.125);
            store.unwrap().write("volume=0.125\n".into(), true);
            assert_eq!(fs::read_to_string(&backup).unwrap(), old);
            assert_eq!(fs::read_to_string(&path).unwrap(), encode(old, ""));
        }
    }

    #[test]
    fn unsupported_unrecoverable_and_externally_modified_files_are_preserved() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.txt");
        let backup = dir.path().join("settings.txt.bak");
        let newer = "settings_version=42\ntheme=dark\n";
        fs::write(&path, "volume=NaN\n").unwrap();
        let (_, store, notice) = load(Some(path.clone()));
        assert!(store.is_none() && matches!(notice, Some(Notice::ReadOnly)));
        fs::write(&path, "volume=0.1\n").unwrap();
        let (_, store, _) = load(Some(path.clone()));
        fs::write(&path, newer).unwrap();
        store.unwrap().write("volume=0.5\n".into(), true);
        assert_eq!(fs::read_to_string(&path).unwrap(), newer);
        assert!(!backup.exists());
        fs::write(&backup, "theme=light\n").unwrap();
        let (_, store, notice) = load(Some(path));
        assert!(store.is_none() && matches!(notice, Some(Notice::Unsupported)));
        assert_eq!(fs::read_to_string(&backup).unwrap(), "theme=light\n");
    }
}

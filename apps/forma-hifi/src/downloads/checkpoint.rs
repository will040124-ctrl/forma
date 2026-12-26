//! A transfer can outlive its queue lease while another caller is playing it.
//! Mirror only its contiguous bytes. A separate record commits the verified
//! length so a crash between flushes never makes an uncommitted tail playable.
#[cfg(test)]
mod tests;
use super::{Action, Progress, Quality, Task};
use folia_core::Download;
use folia_omni::{AudioEntity, AudioPrefix, PlaybackDownload};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use tokio::sync::watch;

const MAX_RECORD: u64 = 4096;
const STEP: u64 = 2 * 1024 * 1024;
const UPDATE: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Saved {
    pub bytes: u64,
    pub total: u64,
    pub quality: Quality,
    pub part: usize,
    pub parts: usize,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    entity: AudioEntity,
    saved: Saved,
    sha256: [u8; 32],
}

#[derive(Clone)]
pub(crate) struct Slot {
    dir: PathBuf,
    stem: String,
    album: bool,
}

fn plain(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    !meta.is_symlink()
}

impl Slot {
    pub fn for_task(ledger: Option<&Path>, task: &Task) -> Option<Self> {
        let ledger = ledger?;
        let mut key = Sha256::new();
        let spec = &task.spec;
        for field in [
            ledger.as_os_str().as_encoded_bytes(),
            spec.root.as_os_str().as_encoded_bytes(),
            spec.target.provider().as_bytes(),
            spec.target.id().as_bytes(),
            spec.quality.id().as_bytes(),
            &[u8::from(spec.target.is_album())],
        ] {
            key.update(field);
            key.update([0]);
        }
        Some(Self {
            dir: ledger.parent()?.join("download-parts-v1"),
            album: spec.target.is_album(),
            stem: format!("{}-{:x}", task.id, key.finalize()),
        })
    }

    fn directory(&self) -> bool {
        self.dir
            .symlink_metadata()
            .is_ok_and(|m| m.is_dir() && plain(&m))
    }

    fn file(&self, ext: &str) -> PathBuf {
        self.dir.join(&self.stem).with_extension(ext)
    }

    pub fn clear(&self) {
        if !self.directory() {
            return;
        }
        for ext in ["json", "part"] {
            let path = self.file(ext);
            if path
                .symlink_metadata()
                .is_ok_and(|m| m.is_file() && plain(&m))
            {
                let _ = fs::remove_file(path);
            }
        }
    }

    fn read(&self) -> Option<Record> {
        if !self.directory() {
            return None;
        }
        let json = self.file("json");
        let meta = json.symlink_metadata().ok()?;
        if !meta.is_file() || !plain(&meta) || meta.len() > MAX_RECORD {
            return None;
        }
        let r: Record = serde_json::from_reader(io::BufReader::new(
            File::open(json).ok()?.take(MAX_RECORD + 1),
        ))
        .ok()?;
        let s = &r.saved;
        let data = self.file("part").symlink_metadata().ok()?;
        (r.entity.valid()
            && r.entity.total() == s.total
            && s.bytes > 0
            && s.bytes < s.total
            && s.part > 0
            && s.part <= s.parts
            && s.parts <= 4096
            && (self.album || s.parts == 1)
            && plain(&data)
            && data.is_file()
            && data.len() >= s.bytes)
            .then_some(r)
    }

    pub fn summary(&self) -> Option<Saved> {
        self.read().map(|r| r.saved)
    }

    pub fn prefix(&self, part: usize, parts: usize) -> Option<(Quality, AudioPrefix)> {
        let r = self.read()?;
        (r.saved.part == part && r.saved.parts == parts).then(|| {
            (
                r.saved.quality,
                AudioPrefix {
                    entity: r.entity,
                    file: self.file("part"),
                    bytes: r.saved.bytes,
                    sha256: r.sha256,
                },
            )
        })
    }

    fn commit(&self, record: &Record) -> io::Result<()> {
        let bytes = serde_json::to_vec(record)?;
        if bytes.len() > MAX_RECORD as usize || !self.directory() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut tmp = tempfile::NamedTempFile::new_in(&self.dir)?;
        tmp.write_all(&bytes)?;
        tmp.as_file().sync_all()?;
        tmp.persist(self.file("json")).map_err(|e| e.error)?;
        Ok(())
    }
}

/// The transfer holds the live lease until the final flush completes.
pub(crate) struct Capture {
    data: Download,
    record: Record,
    output: Option<File>,
    hash: Sha256,
    copied: u64,
    last: Instant,
}

impl Capture {
    pub fn new(lease: &PlaybackDownload, data: &Download, progress: &Progress) -> Option<Self> {
        let entity = lease.resume_entity()?.clone();
        Some(Self {
            data: data.clone(),
            record: Record {
                saved: Saved {
                    bytes: lease.resumed_bytes(),
                    total: entity.total(),
                    quality: progress.quality?,
                    part: progress.part,
                    parts: progress.parts,
                },
                entity,
                sha256: [0; 32],
            },
            output: None,
            hash: Sha256::new(),
            copied: 0,
            last: Instant::now(),
        })
    }

    fn copy_prefix(
        &mut self,
        file: &mut File,
        end: u64,
        stop: &watch::Receiver<Option<Action>>,
    ) -> io::Result<()> {
        let mut block = vec![0; 128 * 1024];
        while self.copied < end {
            if *stop.borrow() == Some(Action::Cancel) {
                return Err(io::ErrorKind::Interrupted.into());
            }
            let size = (end - self.copied).min(block.len() as u64) as usize;
            let size = self.data.read_prefix_at(self.copied, &mut block[..size])?;
            if size == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            self.hash.update(&block[..size]);
            file.write_all(&block[..size])?;
            self.copied += size as u64;
        }
        file.sync_data()
    }

    fn flush(
        &mut self,
        slot: &Slot,
        stop: &watch::Receiver<Option<Action>>,
        force: bool,
    ) -> io::Result<bool> {
        let (n, done, error) = self.data.progress();
        if (done && error.is_none())
            || n >= self.record.saved.total
            || *stop.borrow() == Some(Action::Cancel)
        {
            return Ok(false);
        }
        let previous = self.record.saved.bytes;
        if n <= previous
            || (!done
                && !force
                && previous != 0
                && n - previous < STEP
                && self.last.elapsed() < UPDATE)
        {
            return Ok(!done);
        }
        fs::create_dir_all(&slot.dir)?;
        if !slot.directory() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let file = if let Some(mut file) = self.output.take() {
            self.copy_prefix(&mut file, n, stop)?;
            file
        } else {
            // Never truncate a pre-existing file or follow a link from metadata.
            let mut tmp = tempfile::NamedTempFile::new_in(&slot.dir)?;
            self.copy_prefix(tmp.as_file_mut(), n, stop)?;
            tmp.persist(slot.file("part")).map_err(|e| e.error)?
        };
        self.output = Some(file);
        self.record.saved.bytes = n;
        self.record.sha256 = self.hash.clone().finalize().into();
        slot.commit(&self.record)?;
        self.last = Instant::now();
        Ok(!done)
    }
}

/// A task has one resumable song. Completing a different song must not
/// delete that prefix. All changes share the same ordered writer.
pub(crate) enum Update {
    Track(Box<Capture>),
    Clear(usize),
}

/// One blocking worker per running job. No disk syncs run on a UI or HTTP
/// thread. A failure to save partial bytes never invalidates a complete file.
pub(crate) fn record(
    slot: Slot,
    rx: mpsc::Receiver<Update>,
    stop: watch::Receiver<Option<Action>>,
) {
    let mut current: Option<Box<Capture>> = None;
    loop {
        let next = rx.recv_timeout(Duration::from_millis(400));
        let tick = matches!(next, Err(mpsc::RecvTimeoutError::Timeout));
        if let Some(active) = &mut current
            && !matches!(active.flush(&slot, &stop, !tick), Ok(true))
        {
            current = None;
        }
        match next {
            Ok(Update::Track(item)) => current = Some(item),
            Ok(Update::Clear(part)) => {
                if current
                    .as_ref()
                    .is_some_and(|c| c.record.saved.part == part)
                {
                    current = None;
                }
                if slot.summary().is_some_and(|s| s.part == part) {
                    slot.clear();
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        }
    }
}

//! The ISO reader exposes media duration but not the edit that skips the
//! encoder's lead-in. Only accept a single normal-speed edit on this track.
//! Read box headers directly so an mdat, cover or unknown box is never loaded.
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::ops::Range;
use std::path::Path;

struct Boxes {
    file: File,
    budget: usize,
}

impl Boxes {
    fn read<const N: usize>(&mut self, span: &Range<u64>, offset: u64) -> Option<[u8; N]> {
        let pos = span.start.checked_add(offset)?;
        if pos.checked_add(N as u64)? > span.end {
            return None;
        }
        self.file.seek(SeekFrom::Start(pos)).ok()?;
        let mut bytes = [0; N];
        self.file.read_exact(&mut bytes).ok()?;
        Some(bytes)
    }

    fn find(&mut self, mut span: Range<u64>, tag: &[u8; 4]) -> Option<Range<u64>> {
        while span.start < span.end {
            self.budget = self.budget.checked_sub(1)?;
            let header = self.read::<8>(&span, 0)?;
            let (length, prefix) = match u32::from_be_bytes(header[..4].try_into().ok()?) {
                0 => (span.end - span.start, 8),
                1 => (u64::from_be_bytes(self.read(&span, 8)?), 16),
                n => (u64::from(n), 8),
            };
            let end = span.start.checked_add(length)?;
            if end > span.end || length < prefix {
                return None;
            }
            if &header[4..] == tag {
                return Some(span.start + prefix..end);
            }
            span.start = end;
        }
        None
    }

    // tkhd track ID and mvhd movie clock follow creation/modification times.
    fn after_dates(&mut self, span: Range<u64>) -> Option<u32> {
        let offset = match self.read(&span, 0)? {
            [0] => 12,
            [1] => 20,
            _ => return None,
        };
        Some(u32::from_be_bytes(self.read(&span, offset)?))
    }

    fn edit(&mut self, track: Range<u64>) -> Option<(u64, u64)> {
        let edits = self.find(track, b"edts")?;
        let list = self.find(edits, b"elst")?;
        if u32::from_be_bytes(self.read(&list, 4)?) != 1 {
            return None;
        }
        let (length, start, rate_at) = match self.read(&list, 0)? {
            [0] => (
                u64::from(u32::from_be_bytes(self.read(&list, 8)?)),
                i64::from(i32::from_be_bytes(self.read(&list, 12)?)),
                16,
            ),
            [1] => (
                u64::from_be_bytes(self.read(&list, 8)?),
                i64::from_be_bytes(self.read(&list, 16)?),
                24,
            ),
            _ => return None,
        };
        if length == 0 || u32::from_be_bytes(self.read(&list, rate_at)?) != 0x0001_0000 {
            return None;
        }
        Some((u64::try_from(start).ok()?, length))
    }
}

/// Called only when the media timebase is one tick per source frame.
pub(super) fn audible_span(path: &Path, id: u32, rate: u32, frames: u64) -> Option<(u64, u64)> {
    let file = File::open(path).ok()?;
    let extent = 0..file.metadata().ok()?.len();
    let mut boxes = Boxes { file, budget: 512 };
    let mut movie = boxes.find(extent, b"moov")?;
    let header = boxes.find(movie.clone(), b"mvhd")?;
    let clock = u64::from(boxes.after_dates(header)?);
    loop {
        let track = boxes.find(movie.clone(), b"trak")?;
        movie.start = track.end;
        let header = boxes.find(track.clone(), b"tkhd")?;
        if boxes.after_dates(header)? != id {
            continue;
        }
        let (start, ticks) = boxes.edit(track)?;
        let available = frames.checked_sub(start)?;
        let rate = u64::from(rate);
        let duration = ticks
            .checked_mul(rate)?
            .checked_add(clock / 2)?
            .checked_div(clock)?;
        // Movie times are often rounded to milliseconds. Prefer the exact
        // sample table at the end of a whole-track edit.
        let length = if duration.abs_diff(available) <= rate.div_ceil(clock) {
            available
        } else {
            duration.min(available)
        };
        return (length > 0).then_some((start, length));
    }
}

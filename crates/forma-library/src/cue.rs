//! Pure-Rust CUE sheet parser with UTF-8 + Windows CP936/GBK fallback.

use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub struct CueTrack {
    pub track_no: u32,
    pub title: String,
    pub artist: Option<String>,
    pub file: PathBuf,
    pub start_secs: f64,
    pub end_secs: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CueSheet {
    pub album: String,
    pub album_artist: Option<String>,
    pub tracks: Vec<CueTrack>,
}

fn decode_cue_bytes(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    if let Ok(s) = std::str::from_utf8(bytes) {
        return s.to_owned();
    }
    #[cfg(windows)]
    {
        // Decode GBK/CP936 Chinese ANSI CUE sheets via kernel32 MultiByteToWideChar.
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn MultiByteToWideChar(
                code_page: u32,
                dw_flags: u32,
                lp_multi_byte_str: *const u8,
                cb_multi_byte: i32,
                lp_wide_char_str: *mut u16,
                cch_wide_char: i32,
            ) -> i32;
        }
        unsafe {
            let needed = MultiByteToWideChar(936, 0, bytes.as_ptr(), bytes.len() as i32, std::ptr::null_mut(), 0);
            if needed > 0 {
                let mut wide = vec![0u16; needed as usize];
                let written = MultiByteToWideChar(936, 0, bytes.as_ptr(), bytes.len() as i32, wide.as_mut_ptr(), needed);
                if written > 0 {
                    return String::from_utf16_lossy(&wide[..written as usize]);
                }
            }
        }
    }
    String::from_utf8_lossy(bytes).into_owned()
}

fn strip_quotes(s: &str) -> String {
    let t = s.trim();
    if t.len() >= 2 && t.starts_with('"') && t.ends_with('"') {
        t[1..t.len() - 1].to_owned()
    } else {
        t.to_owned()
    }
}

/// Converts CUE timestamp `MM:SS:FF` (75 CD frames per second) to seconds.
pub fn parse_cue_time(spec: &str) -> Option<f64> {
    let parts: Vec<&str> = spec.trim().split(':').collect();
    if parts.len() != 3 {
        return None;
    }
    let mins: f64 = parts[0].parse().ok()?;
    let secs: f64 = parts[1].parse().ok()?;
    let frames: f64 = parts[2].parse().ok()?;
    Some(mins * 60.0 + secs + frames / 75.0)
}

fn parse_file_arg(rest: &str) -> Option<String> {
    let trimmed = rest.trim();
    if let Some(after_quote) = trimmed.strip_prefix('"') {
        let end = after_quote.find('"')?;
        return Some(after_quote[..end].to_owned());
    }
    trimmed.split_whitespace().next().map(ToOwned::to_owned)
}

pub fn parse_cue_str(cue_dir: &Path, text: &str) -> Result<CueSheet, String> {
    let mut album = String::new();
    let mut album_artist = None;
    let mut current_file: Option<PathBuf> = None;

    struct PendingTrack {
        track_no: u32,
        title: String,
        artist: Option<String>,
        file: PathBuf,
        start_secs: Option<f64>,
    }
    let mut tracks: Vec<PendingTrack> = Vec::new();
    let mut current: Option<PendingTrack> = None;

    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let (kw, rest) = match line.split_once(char::is_whitespace) {
            Some((k, r)) => (k.to_ascii_uppercase(), r.trim()),
            None => continue,
        };
        match kw.as_str() {
            "FILE" => {
                if let Some(name) = parse_file_arg(rest) {
                    current_file = Some(cue_dir.join(name));
                }
            }
            "TRACK" => {
                if let Some(prev) = current.take() {
                    tracks.push(prev);
                }
                let no = rest
                    .split_whitespace()
                    .next()
                    .and_then(|s| s.parse::<u32>().ok())
                    .unwrap_or(tracks.len() as u32 + 1);
                if let Some(file) = current_file.clone() {
                    current = Some(PendingTrack {
                        track_no: no,
                        title: String::new(),
                        artist: None,
                        file,
                        start_secs: None,
                    });
                }
            }
            "TITLE" => {
                let val = strip_quotes(rest);
                if let Some(tr) = &mut current {
                    tr.title = val;
                } else {
                    album = val;
                }
            }
            "PERFORMER" => {
                let val = strip_quotes(rest);
                if let Some(tr) = &mut current {
                    tr.artist = Some(val);
                } else {
                    album_artist = Some(val);
                }
            }
            "INDEX" => {
                let mut parts = rest.split_whitespace();
                let idx = parts.next().unwrap_or_default();
                let time = parts.next().and_then(parse_cue_time);
                if idx == "01"
                    && let Some(tr) = &mut current
                {
                    tr.start_secs = time;
                }
            }
            _ => {}
        }
    }
    if let Some(prev) = current.take() {
        tracks.push(prev);
    }

    let mut out = Vec::new();
    let valid: Vec<PendingTrack> = tracks
        .into_iter()
        .filter(|t| t.start_secs.is_some())
        .collect();
    if valid.is_empty() {
        return Err("CUE 未包含有效 TRACK / INDEX 01".into());
    }
    for i in 0..valid.len() {
        let cur = &valid[i];
        let start = cur.start_secs.unwrap_or(0.0);
        let end = valid
            .get(i + 1)
            .filter(|next| next.file == cur.file)
            .and_then(|next| next.start_secs)
            .filter(|&e| e > start);
        out.push(CueTrack {
            track_no: cur.track_no,
            title: if cur.title.is_empty() {
                format!("Track {:02}", cur.track_no)
            } else {
                cur.title.clone()
            },
            artist: cur.artist.clone().or_else(|| album_artist.clone()),
            file: cur.file.clone(),
            start_secs: start,
            end_secs: end,
        });
    }
    Ok(CueSheet {
        album,
        album_artist,
        tracks: out,
    })
}

pub fn parse_cue_file(path: &Path) -> Result<CueSheet, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let text = decode_cue_bytes(&bytes);
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    parse_cue_str(dir, &text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cue_frames_and_slices_durations() {
        let cue = r#"
PERFORMER "北岛电台"
TITLE "回声 (整轨)"
FILE "album.flac" WAVE
  TRACK 01 AUDIO
    TITLE "序曲"
    INDEX 01 00:00:00
  TRACK 02 AUDIO
    TITLE "玻璃雨"
    PERFORMER "林岸"
    INDEX 01 01:30:37
"#;
        let sheet = parse_cue_str(Path::new("D:/Music"), cue).unwrap();
        assert_eq!(sheet.album, "回声 (整轨)");
        assert_eq!(sheet.album_artist.as_deref(), Some("北岛电台"));
        assert_eq!(sheet.tracks.len(), 2);
        assert_eq!(sheet.tracks[0].start_secs, 0.0);
        assert!((sheet.tracks[0].end_secs.unwrap() - (90.0 + 37.0 / 75.0)).abs() < 1e-4);
        assert_eq!(sheet.tracks[1].artist.as_deref(), Some("林岸"));
        assert_eq!(sheet.tracks[1].end_secs, None);
    }
}

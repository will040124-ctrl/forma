use super::*;

// Structured templates keep separators and absolute paths out of metadata.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Naming {
    #[default]
    Classic,
    Title,
    TitleArtist,
    ArtistTitleId,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Folder {
    #[default]
    Flat,
    Artist,
    ArtistAlbum,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Output {
    pub template: Option<String>,
    pub naming: Naming,
    pub folder: Folder,
    pub cover: bool,
    pub lyrics: bool,
    pub tags: bool,
}

impl Default for Output {
    fn default() -> Self {
        Self {
            template: None,
            naming: Naming::Classic,
            folder: Folder::Flat,
            cover: true,
            lyrics: true,
            tags: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Options {
    pub parallel: usize,
    pub kib: u64,
    pub output: Output,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            parallel: 1,
            kib: 0,
            output: Output::default(),
        }
    }
}

impl Options {
    pub fn valid(&self) -> bool {
        self.output.valid()
            && (1..=6).contains(&self.parallel)
            && matches!(self.kib, 0 | 128..=102400)
    }
}

impl Spec {
    // Estimate library output only. Cache, sidecars and staging can use more space.
    pub fn estimate(&self, active: Option<&Active>) -> Option<u64> {
        if let Some(pg) = active.map(|a| &a.progress) {
            if let Some(size) = pg.album_estimate {
                return Some(size);
            }
            if let Some(bytes) = pg.total {
                return Some(bytes.saturating_mul(pg.parts.max(1) as u64));
            }
        }
        let Target::Single(song) = &self.target else {
            return None;
        };
        estimate_song(song, self.quality)
    }
}

pub(crate) fn estimate_song(song: &OnlineSong, quality: Quality) -> Option<u64> {
    if !song.duration.is_finite() || song.duration <= 0. {
        return None;
    }
    let kbps = match quality {
        Quality::Standard => 128,
        Quality::High => 192,
        Quality::Ultra => 320,
        Quality::Lossless => 1000,
        Quality::Hires => 3000,
    };
    Some((song.duration * (kbps * 125) as f64).ceil() as u64)
}

// Split before interpolation. A provider string containing a slash or the
// spelling of another token must never introduce path components or syntax.
pub(crate) fn expand_part(part: &str, song: Option<&OnlineSong>) -> Option<String> {
    let mut result = String::new();
    let mut rest = part;
    while let Some((literal, tail)) = rest.split_once('{') {
        if literal.contains('}') {
            return None;
        }
        let (token, remaining) = tail.split_once('}')?;
        result.push_str(literal);
        let field = match token {
            "artist" => song.map(|s| s.artist.as_str()),
            "album" => song.map(|s| s.album.as_str()),
            "title" => song.map(|s| s.title.as_str()),
            "id" => song.map(|s| s.id.as_str()),
            "source" => song.map(|s| s.provider.as_str()),
            _ => return None,
        };
        result.push_str(field.unwrap_or_default());
        rest = remaining;
    }
    if rest.contains('}') {
        return None;
    }
    result.push_str(rest);
    Some(result)
}

impl Output {
    pub fn valid(&self) -> bool {
        let Some(text) = &self.template else {
            return true;
        };
        if text.len() > 384
            || text
                .chars()
                .any(|c| c.is_control() || r#"<>:"\|?*"#.contains(c))
        {
            return false;
        }
        let mut parts = text.rsplit('/');
        let Some(stem) = parts.next() else {
            return false;
        };
        (stem.contains("{title}") || stem.contains("{id}"))
            && expand_part(stem, None).is_some()
            && parts.clone().count() <= 2
            && parts.all(|part| {
                !part.trim_matches([' ', '.']).is_empty() && expand_part(part, None).is_some()
            })
    }
}

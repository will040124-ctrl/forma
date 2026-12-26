//! Non-destructive album edits. File paths can change, so the key follows
//! the library's album grouping. Cover names are content hashes only.
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::Arc,
};

use forma_library::Track;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const MAX_BYTES: u64 = 8 * 1024 * 1024;
const EDGE: u32 = 1024;
const FILE: &str = "album-info-v1.json";

pub(super) type Rows = BTreeMap<String, Data>;

#[derive(Default, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Data {
    pub year: String,
    pub genre: String,
    pub label: String,
    pub art: Option<String>,
}

impl Data {
    pub fn validate(&self) -> Result<(), &'static str> {
        if !self.year.is_empty()
            && !(self.year.len() == 4
                && self.year.bytes().all(|c| c.is_ascii_digit())
                && !self.year.starts_with('0'))
        {
            return Err(crate::i18n::text("发行年份请填写四位数字，或留空", "Enter a four-digit year or leave blank."));
        }
        if [&self.genre, &self.label]
            .iter()
            .any(|s| s.chars().count() > 100 || s.chars().any(char::is_control))
        {
            return Err(crate::i18n::text("流派和唱片公司各限 100 个字符，请移除换行", "Genre and label must each fit on one line of up to 100 characters."));
        }
        if let Some(art) = &self.art
            && (art.len() != 64 || !art.bytes().all(|c| c.is_ascii_hexdigit()))
        {
            return Err(crate::i18n::text("封面标识损坏", "Invalid cover ID"));
        }
        Ok(())
    }
    pub fn update(&self, rows: &mut Rows, key: String) {
        if self == &Data::default() {
            rows.remove(&key);
        } else {
            rows.insert(key, self.clone());
        }
    }
}

/// Keep compilations together when tracks have different performers and no
/// album artist. The directory helps infer credits but never enters the key,
/// so moving the album leaves the user's edits attached.
pub(crate) fn album_keys(tracks: &[Track]) -> impl Iterator<Item = Arc<str>> + '_ {
    use std::collections::{BTreeSet, HashMap};
    fn uncredited(t: &Track) -> (&str, Option<&Path>) {
        (t.album.as_str(), t.path.parent())
    }
    fn make(kind: char, owner: &str, title: &str) -> Arc<str> {
        format!("{kind}{}:{owner}{title}", owner.len()).into()
    }
    let mut credits = HashMap::<_, BTreeSet<_>>::new();
    for t in tracks {
        if t.online_album_id.is_none() && t.album_artist.is_none() {
            credits
                .entry(uncredited(t))
                .or_default()
                .insert(t.artist.as_str());
        }
    }
    let inferred: HashMap<_, _> = credits
        .into_iter()
        .map(|(k, artists)| {
            let title = k.0;
            let id = if title.trim().is_empty() {
                make('u', "", title)
            } else if artists.len() == 1 {
                make('a', artists.first().unwrap(), title)
            } else {
                let mut hash = Sha256::new();
                for artist in artists {
                    hash.update((artist.len() as u64).to_le_bytes());
                    hash.update(artist.as_bytes());
                }
                make('c', &format!("{:x}", hash.finalize()), title)
            };
            (k, id)
        })
        .collect();
    tracks.iter().map(move |t| {
        if let Some(id) = &t.online_album_id {
            make('n', id, &t.album)
        } else if let Some(artist) = &t.album_artist {
            make('a', artist, &t.album)
        } else {
            inferred[&uncredited(t)].clone()
        }
    })
}

pub(super) fn load(root: &Path) -> io::Result<Rows> {
    let path = root.join(FILE);
    let size = match fs::metadata(&path) {
        Ok(meta) => meta.len(),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Rows::new()),
        Err(e) => return Err(e),
    };
    if size > MAX_BYTES {
        return Err(io::Error::other("album info too large"));
    }
    let data: Rows = serde_json::from_slice(&fs::read(path)?)?;
    for item in data.values() {
        item.validate().map_err(io::Error::other)?;
    }
    Ok(data)
}

pub(super) fn art_path(root: &Path, name: &str) -> PathBuf {
    root.join("album-covers").join(format!("{name}.png"))
}

fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("missing profile"))?;
    fs::create_dir_all(parent)?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    file.persist(path).map_err(|e| e.error)?;
    Ok(())
}

pub(super) fn commit(root: &Path, data: &Rows, pic: Option<&Picture>) -> io::Result<()> {
    let bytes = serde_json::to_vec(data)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(io::Error::other("album info too large"));
    }
    // Commit the cover first. An interrupted update must never point to an
    // incomplete cover, and previously referenced images remain untouched.
    if let Some(p) = pic {
        write(&art_path(root, &p.digest), &p.bytes)?;
    }
    write(&root.join(FILE), &bytes)
}

#[derive(Clone)]
pub(super) struct Picture {
    pub digest: String,
    pub bytes: Arc<[u8]>,
    pub preview: Arc<gpui::RenderImage>,
}
impl Picture {
    pub fn load(path: &Path) -> Option<Self> {
        Self::from_cover(forma_library::file_cover_rgba(path, EDGE)?)
    }
    fn from_cover(cover: forma_library::Cover) -> Option<Self> {
        let rgba = image::RgbaImage::from_raw(cover.width, cover.height, cover.rgba.to_vec())?;
        let image = image::DynamicImage::ImageRgba8(rgba);
        let mut bytes = io::Cursor::new(Vec::new());
        image.write_to(&mut bytes, image::ImageFormat::Png).ok()?;
        let bytes = bytes.into_inner();
        let thumb = image.thumbnail(256, 256).into_rgba8();
        let preview =
            crate::visual::rgba_to_render_image(thumb.as_raw(), thumb.width(), thumb.height())?;
        Some(Self {
            digest: format!("{:x}", Sha256::digest(&bytes)),
            bytes: bytes.into(),
            preview,
        })
    }
}

#[derive(Default)]
pub(super) struct Suggestions {
    pub fields: Data,
    pub picture: Option<Picture>,
    pub ambiguous: bool,
}

// Only fill a field when tagged tracks agree. A mixed compilation should
// never silently inherit one arbitrary track's genre or record label.
fn consensus(values: &mut Vec<String>, ambiguous: &mut bool) -> String {
    let Some(first) = values.pop() else {
        return String::new();
    };
    if values.iter().any(|s| !s.eq_ignore_ascii_case(&first)) {
        *ambiguous = true;
        String::new()
    } else {
        first
    }
}

pub(super) fn suggest(files: Vec<PathBuf>, need_cover: bool) -> Suggestions {
    let mut out = Suggestions::default();
    let mut years = Vec::new();
    let mut labels = Vec::new();
    let mut genres = Vec::new();
    for file in files {
        if let Some(tags) = forma_library::tag::album_tags(&file) {
            if let Some(y) = tags.year {
                years.push(y.to_string());
            }
            if let Some(g) = tags.genre {
                genres.push(g);
            }
            if let Some(l) = tags.label {
                labels.push(l);
            }
        }
        if need_cover && out.picture.is_none() {
            out.picture = forma_library::cover_rgba(&file, EDGE)
                .and_then(Picture::from_cover)
                .or_else(|| {
                    let dir = file.parent()?;
                    [
                        "front.jpg",
                        "front.png",
                        "front.webp",
                        "folder.webp",
                        "cover.webp",
                    ]
                    .iter()
                    .find_map(|name| Picture::load(&dir.join(name)))
                });
        }
    }
    out.fields.year = consensus(&mut years, &mut out.ambiguous);
    out.fields.genre = consensus(&mut genres, &mut out.ambiguous);
    out.fields.label = consensus(&mut labels, &mut out.ambiguous);
    out
}

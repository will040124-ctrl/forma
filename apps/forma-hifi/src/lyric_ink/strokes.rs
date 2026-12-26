//! Shared pressure paths. The rain and wall renderers supply their own material.
use flate2::read::GzDecoder;
use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Once, OnceLock};

/// One stroke's normalized centre line in em units (`0..1`, y-down) with cumulative arc length.
#[derive(Clone, Debug)]
pub struct Stroke {
    pub pts: Vec<(f32, f32)>,
    pub cum: Vec<f32>,
    pub len: f32,
}

impl Stroke {
    fn from_points(pts: Vec<(f32, f32)>) -> Option<Self> {
        if pts.len() < 2 {
            return None;
        }
        let mut cum = Vec::with_capacity(pts.len());
        cum.push(0.0);
        for pair in pts.windows(2) {
            let dx = pair[1].0 - pair[0].0;
            let dy = pair[1].1 - pair[0].1;
            cum.push(cum.last().copied().unwrap_or(0.0) + dx.hypot(dy));
        }
        let len = cum.last().copied().unwrap_or(0.0);
        (len > 0.004).then_some(Self { pts, cum, len })
    }

    /// Interpolated point and unit normal `[x, y, nx, ny]` at arc length `s`.
    pub fn point_at(&self, s: f32) -> [f32; 4] {
        let s = s.clamp(0.0, self.len);
        let mut i = 1;
        while i < self.pts.len() - 1 && self.cum[i] < s {
            i += 1;
        }
        let a = self.pts[i - 1];
        let b = self.pts[i];
        let seg = (self.cum[i] - self.cum[i - 1]).max(1e-6);
        let k = ((s - self.cum[i - 1]) / seg).clamp(0.0, 1.0);
        let dx = (b.0 - a.0) / seg;
        let dy = (b.1 - a.1) / seg;
        [a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k, -dy, dx]
    }
}

/// Complete stroke-order skeleton for a character.
#[derive(Clone, Debug)]
pub struct GlyphInk {
    pub strokes: Vec<Stroke>,
    pub total: f32,
}

impl GlyphInk {
    pub(super) fn from_polylines(polys: Vec<Vec<(f32, f32)>>) -> Option<Self> {
        let strokes: Vec<Stroke> = polys.into_iter().filter_map(Stroke::from_points).collect();
        let total: f32 = strokes.iter().map(|s| s.len).sum();
        (!strokes.is_empty() && total > 0.005).then_some(Self { strokes, total })
    }
}

/* ══════════════════════════ AnimCJK NBST Loader ══════════════════════════ */

const STROKES_FILENAME: &str = "nebbia-strokes.bin.gz";
const MAX_DECODED_GLYPHS: usize = 256;

static STROKES_EPOCH: AtomicU64 = AtomicU64::new(0);
pub(crate) const BUNDLED_STROKES: &[u8] =
    include_bytes!("../../../../vendor/folia-rust/assets/nebbia/nebbia-strokes.bin.gz");

/// Memory-compact lazy index over decompressed `NBST` stroke data (~2 MB flat
/// instead of expanding 11,000+ characters into subdivided polylines).
pub struct NbstIndex {
    data: Vec<u8>,
    offsets: HashMap<char, u32>,
    cache: HashMap<char, Arc<GlyphInk>>,
}

impl NbstIndex {
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.offsets.len()
    }

    #[cfg(test)]
    pub fn contains_key(&self, ch: &char) -> bool {
        self.offsets.contains_key(ch)
    }

    pub fn get(&mut self, ch: char) -> Option<Arc<GlyphInk>> {
        if let Some(hit) = self.cache.get(&ch) {
            return Some(Arc::clone(hit));
        }
        let &offset = self.offsets.get(&ch)?;
        let mut at = offset as usize;
        let stroke_count = read_u16(&self.data, &mut at).ok()? as usize;
        let mut polys = Vec::with_capacity(stroke_count);
        for _ in 0..stroke_count {
            let point_count = read_u16(&self.data, &mut at).ok()? as usize;
            let mut median = Vec::with_capacity(point_count);
            for _ in 0..point_count {
                let x = f32::from(read_i16(&self.data, &mut at).ok()?) / 1024.0;
                let y = f32::from(read_i16(&self.data, &mut at).ok()?) / 1024.0;
                median.push((x, y));
            }
            if median.len() > 1 {
                polys.push(catmull_rom(&median, 2));
            }
        }
        let ink = Arc::new(GlyphInk::from_polylines(polys)?);
        if self.cache.len() >= MAX_DECODED_GLYPHS {
            self.cache.clear();
        }
        self.cache.insert(ch, Arc::clone(&ink));
        Some(ink)
    }
}

pub(crate) fn clear_paths() {
    if let Some(index) = cjk_store()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_mut()
    {
        index.cache = HashMap::new();
    }
}

#[cfg(test)]
pub(crate) fn can_write_line(text: &str) -> bool {
    text.chars()
        .all(|ch| super::timing_gap(ch) || glyph_ink(ch).is_some())
}

fn cjk_store() -> &'static Mutex<Option<NbstIndex>> {
    static STORE: OnceLock<Mutex<Option<NbstIndex>>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(None))
}

fn ascii_store() -> &'static HashMap<char, Arc<GlyphInk>> {
    static STORE: OnceLock<HashMap<char, Arc<GlyphInk>>> = OnceLock::new();
    STORE.get_or_init(build_handwritten_ascii_table)
}

/// Older installers ship an adjacent stroke file. Keep explicit overrides and
/// prefer the self-contained copy to any unrelated files in the working directory.
fn adjacent_strokes() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    [
        dir.join("assets").join("nebbia").join(STROKES_FILENAME),
        dir.join("assets").join(STROKES_FILENAME),
        dir.join(STROKES_FILENAME),
    ]
    .into_iter()
    .find(|path| path.is_file())
}

pub(crate) fn load_strokes(override_path: Option<&Path>) -> Option<NbstIndex> {
    let file = override_path.and_then(|path| File::open(path).ok());
    file.and_then(|f| read_strokes(f).ok())
        .or_else(|| read_strokes(BUNDLED_STROKES).ok())
}

pub(crate) fn read_strokes(source: impl Read) -> Result<NbstIndex, String> {
    const LIMIT: u64 = 16 * 1024 * 1024;
    let mut raw = Vec::new();
    GzDecoder::new(source)
        .take(LIMIT + 1)
        .read_to_end(&mut raw)
        .map_err(|e| format!("gzip decode: {e}"))?;
    if raw.len() as u64 > LIMIT {
        return Err("NBST exceeds maximum size".into());
    }
    raw.shrink_to_fit();
    index_nbst(raw)
}

pub(crate) fn index_nbst(data: Vec<u8>) -> Result<NbstIndex, String> {
    if data.len() < 12 || &data[0..4] != b"NBST" {
        return Err("missing NBST header".into());
    }
    let mut at = 4usize;
    let ver = read_u32(&data, &mut at)?;
    if ver != 1 {
        return Err(format!("unsupported NBST version {ver}"));
    }
    let count = read_u32(&data, &mut at)? as usize;
    if count == 0 || count > (data.len() - at) / 6 {
        return Err("invalid NBST entry count".into());
    }
    let mut offsets = HashMap::with_capacity(count);
    for _ in 0..count {
        let cp = read_u32(&data, &mut at)?;
        let ch = char::from_u32(cp).ok_or_else(|| format!("invalid codepoint {cp:#x}"))?;
        let stroke_offset = u32::try_from(at).map_err(|_| "NBST offset overflow".to_string())?;
        let stroke_count = read_u16(&data, &mut at)? as usize;
        let mut has_stroke = false;
        for _ in 0..stroke_count {
            let point_count = read_u16(&data, &mut at)? as usize;
            let bytes = point_count
                .checked_mul(4)
                .ok_or_else(|| "NBST point count overflow".to_string())?;
            let end = at
                .checked_add(bytes)
                .filter(|&e| e <= data.len())
                .ok_or_else(|| "truncated NBST stream".to_string())?;
            at = end;
            if point_count > 1 {
                has_stroke = true;
            }
        }
        if has_stroke {
            offsets.insert(ch, stroke_offset);
        }
    }
    if offsets.is_empty() || at != data.len() {
        return Err("empty or malformed NBST table".into());
    }
    offsets.shrink_to_fit();
    Ok(NbstIndex {
        data,
        offsets,
        cache: HashMap::with_capacity(128),
    })
}

fn read_n<const N: usize>(data: &[u8], at: &mut usize) -> Result<[u8; N], String> {
    let end = at
        .checked_add(N)
        .filter(|&e| e <= data.len())
        .ok_or_else(|| "truncated NBST stream".to_string())?;
    let mut buf = [0u8; N];
    buf.copy_from_slice(&data[*at..end]);
    *at = end;
    Ok(buf)
}

fn read_u32(data: &[u8], at: &mut usize) -> Result<u32, String> {
    Ok(u32::from_le_bytes(read_n::<4>(data, at)?))
}

fn read_u16(data: &[u8], at: &mut usize) -> Result<u16, String> {
    Ok(u16::from_le_bytes(read_n::<2>(data, at)?))
}

fn read_i16(data: &[u8], at: &mut usize) -> Result<i16, String> {
    Ok(i16::from_le_bytes(read_n::<2>(data, at)?))
}

pub(super) fn catmull_rom(pts: &[(f32, f32)], subdivisions: usize) -> Vec<(f32, f32)> {
    if pts.len() < 3 || subdivisions == 0 {
        return pts.to_vec();
    }
    let mut out = Vec::with_capacity((pts.len() - 1) * subdivisions + 1);
    for i in 0..pts.len() - 1 {
        let p0 = pts[i.saturating_sub(1)];
        let p1 = pts[i];
        let p2 = pts[i + 1];
        let p3 = pts[(i + 2).min(pts.len() - 1)];
        for k in 0..subdivisions {
            let t = k as f32 / subdivisions as f32;
            let t2 = t * t;
            let t3 = t2 * t;
            let eval = |a: f32, b: f32, c: f32, d: f32| {
                0.5 * (2.0 * b
                    + (-a + c) * t
                    + (2.0 * a - 5.0 * b + 4.0 * c - d) * t2
                    + (-a + 3.0 * b - 3.0 * c + d) * t3)
            };
            out.push((eval(p0.0, p1.0, p2.0, p3.0), eval(p0.1, p1.1, p2.1, p3.1)));
        }
    }
    out.push(*pts.last().unwrap());
    out
}

/// Starts loading AnimCJK strokes on a background thread (safe to call repeatedly).
pub fn warm_strokes() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let _ = std::thread::Builder::new()
            .name("forma-nebbia-strokes".into())
            .spawn(|| {
                let external = std::env::var_os("FOLIA_NEBBIA_STROKES");
                let disabled = external.as_ref().is_some_and(|v| {
                    matches!(
                        v.to_string_lossy().to_ascii_lowercase().as_str(),
                        "off" | "0" | "false"
                    )
                });
                if !disabled {
                    let path = external.map(PathBuf::from).or_else(adjacent_strokes);
                    let index = load_strokes(path.as_deref());
                    *cjk_store().lock().unwrap_or_else(|e| e.into_inner()) = index;
                }
                STROKES_EPOCH.fetch_add(1, Ordering::Release);
            });
    });
}

/// Returns current stroke table version (increments once AnimCJK finishes loading).
pub fn strokes_epoch() -> u64 {
    STROKES_EPOCH.load(Ordering::Acquire)
}

fn handwritten(ch: char) -> Option<&'static Arc<GlyphInk>> {
    let table = ascii_store();
    table.get(&ch).or_else(|| {
        let ascii = match ch {
            '\u{ff01}'..='\u{ff5e}' => char::from_u32(ch as u32 - 0xfee0)?,
            '“' | '”' => '"',
            '‐' | '‑' => '-',
            '・' => '·',
            '‘' => '\'',
            _ => return None,
        };
        table.get(&ascii)
    })
}

pub fn glyph_ink(ch: char) -> Option<Arc<GlyphInk>> {
    if let Some(ink) = handwritten(ch) {
        return Some(Arc::clone(ink));
    }
    cjk_store()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_mut()?
        .get(ch)
}

/* ══════════════════ Handwritten Natural-Stroke ASCII Table ══════════════════ */

fn smooth_pts(pts: &[(f32, f32)]) -> Vec<(f32, f32)> {
    // Apply natural handwritten italic cursive slant before spline smoothing.
    let slanted: Vec<(f32, f32)> = pts
        .iter()
        .map(|&(x, y)| {
            let sx = (0.5 + (x - 0.5) * 0.90 + (0.5 - y) * 0.26).clamp(0.03, 0.97);
            (sx, y)
        })
        .collect();
    if slanted.len() >= 3 {
        catmull_rom(&slanted, 3)
    } else {
        slanted
    }
}

#[rustfmt::skip]
fn build_handwritten_ascii_table() -> HashMap<char, Arc<GlyphInk>> {
    let mut map = HashMap::new();
    let mut add = |ch: char, strokes: &[&[(f32, f32)]]| {
        let polys: Vec<Vec<(f32, f32)>> = strokes.iter().map(|s| smooth_pts(s)).collect();
        if let Some(ink) = GlyphInk::from_polylines(polys) {
            map.insert(ch, Arc::new(ink));
        }
    };

    // Uppercase A-Z (natural human handwriting stroke order)
    add('A', &[&[(0.50, 0.14), (0.20, 0.86)], &[(0.50, 0.14), (0.80, 0.86)], &[(0.31, 0.62), (0.69, 0.62)]]);
    add('B', &[
        &[(0.26, 0.14), (0.26, 0.86)],
        &[(0.26, 0.15), (0.58, 0.15), (0.72, 0.24), (0.70, 0.40), (0.56, 0.48), (0.26, 0.49)],
        &[(0.26, 0.49), (0.60, 0.49), (0.76, 0.60), (0.74, 0.77), (0.58, 0.86), (0.26, 0.86)],
    ]);
    add('C', &[&[(0.78, 0.25), (0.62, 0.14), (0.38, 0.16), (0.23, 0.34), (0.22, 0.64), (0.36, 0.83), (0.62, 0.86), (0.79, 0.74)]]);
    add('D', &[
        &[(0.25, 0.14), (0.25, 0.86)],
        &[(0.25, 0.15), (0.56, 0.16), (0.76, 0.30), (0.80, 0.52), (0.74, 0.73), (0.55, 0.85), (0.25, 0.86)],
    ]);
    add('E', &[&[(0.26, 0.14), (0.26, 0.86)], &[(0.26, 0.15), (0.76, 0.15)], &[(0.26, 0.49), (0.68, 0.49)], &[(0.26, 0.86), (0.78, 0.86)]]);
    add('F', &[&[(0.27, 0.14), (0.27, 0.86)], &[(0.27, 0.15), (0.78, 0.15)], &[(0.27, 0.49), (0.68, 0.49)]]);
    add('G', &[
        &[(0.78, 0.25), (0.60, 0.14), (0.36, 0.17), (0.22, 0.37), (0.22, 0.65), (0.38, 0.84), (0.63, 0.86), (0.78, 0.74), (0.78, 0.54), (0.53, 0.54)],
    ]);
    add('H', &[&[(0.25, 0.14), (0.25, 0.86)], &[(0.75, 0.14), (0.75, 0.86)], &[(0.25, 0.49), (0.75, 0.49)]]);
    add('I', &[&[(0.34, 0.15), (0.66, 0.15)], &[(0.50, 0.15), (0.50, 0.85)], &[(0.34, 0.85), (0.66, 0.85)]]);
    add('J', &[&[(0.64, 0.15), (0.64, 0.66), (0.56, 0.82), (0.40, 0.86), (0.26, 0.78)]]);
    add('K', &[&[(0.25, 0.14), (0.25, 0.86)], &[(0.77, 0.15), (0.26, 0.52)], &[(0.39, 0.43), (0.79, 0.86)]]);
    add('L', &[&[(0.27, 0.14), (0.27, 0.86), (0.77, 0.86)]]);
    add('M', &[&[(0.18, 0.86), (0.20, 0.15)], &[(0.20, 0.15), (0.50, 0.60), (0.80, 0.15)], &[(0.80, 0.15), (0.82, 0.86)]]);
    add('N', &[&[(0.24, 0.86), (0.24, 0.14)], &[(0.24, 0.14), (0.76, 0.86)], &[(0.76, 0.86), (0.76, 0.14)]]);
    add('O', &[&[(0.50, 0.14), (0.28, 0.22), (0.20, 0.50), (0.29, 0.78), (0.50, 0.86), (0.72, 0.78), (0.80, 0.50), (0.71, 0.22), (0.50, 0.14)]]);
    add('P', &[
        &[(0.26, 0.14), (0.26, 0.86)],
        &[(0.26, 0.15), (0.60, 0.15), (0.76, 0.25), (0.76, 0.42), (0.60, 0.52), (0.26, 0.52)],
    ]);
    add('Q', &[
        &[(0.50, 0.14), (0.28, 0.22), (0.20, 0.50), (0.29, 0.78), (0.50, 0.86), (0.72, 0.78), (0.80, 0.50), (0.71, 0.22), (0.50, 0.14)],
        &[(0.56, 0.68), (0.82, 0.90)],
    ]);
    add('R', &[
        &[(0.26, 0.14), (0.26, 0.86)],
        &[(0.26, 0.15), (0.59, 0.15), (0.75, 0.25), (0.75, 0.42), (0.58, 0.51), (0.26, 0.51)],
        &[(0.48, 0.51), (0.78, 0.86)],
    ]);
    add('S', &[&[(0.74, 0.24), (0.56, 0.14), (0.34, 0.18), (0.26, 0.32), (0.34, 0.45), (0.64, 0.54), (0.77, 0.67), (0.70, 0.82), (0.48, 0.87), (0.25, 0.78)]]);
    add('T', &[&[(0.18, 0.15), (0.82, 0.15)], &[(0.50, 0.15), (0.50, 0.86)]]);
    add('U', &[&[(0.24, 0.15), (0.24, 0.64), (0.34, 0.82), (0.50, 0.86), (0.66, 0.82), (0.76, 0.64), (0.76, 0.15)]]);
    add('V', &[&[(0.20, 0.15), (0.50, 0.86), (0.80, 0.15)]]);
    add('W', &[&[(0.14, 0.15), (0.31, 0.86), (0.50, 0.38), (0.69, 0.86), (0.86, 0.15)]]);
    add('X', &[&[(0.22, 0.15), (0.78, 0.86)], &[(0.78, 0.15), (0.22, 0.86)]]);
    add('Y', &[&[(0.20, 0.15), (0.50, 0.50)], &[(0.80, 0.15), (0.50, 0.50), (0.50, 0.86)]]);
    add('Z', &[&[(0.22, 0.16), (0.78, 0.16), (0.22, 0.85), (0.78, 0.85)]]);

    // Lowercase a-z (handwritten natural stroke order, baseline ~0.85, x-height ~0.40)
    add('a', &[
        &[(0.68, 0.48), (0.54, 0.39), (0.34, 0.44), (0.25, 0.62), (0.32, 0.81), (0.52, 0.85), (0.69, 0.72)],
        &[(0.70, 0.40), (0.70, 0.78), (0.75, 0.85)],
    ]);
    add('b', &[
        &[(0.27, 0.14), (0.27, 0.86)],
        &[(0.27, 0.52), (0.44, 0.40), (0.66, 0.44), (0.75, 0.62), (0.66, 0.81), (0.44, 0.85), (0.27, 0.75)],
    ]);
    add('c', &[&[(0.73, 0.48), (0.58, 0.39), (0.36, 0.43), (0.25, 0.62), (0.35, 0.82), (0.57, 0.86), (0.74, 0.77)]]);
    add('d', &[
        &[(0.71, 0.50), (0.55, 0.39), (0.34, 0.44), (0.25, 0.63), (0.35, 0.82), (0.56, 0.85), (0.71, 0.74)],
        &[(0.72, 0.14), (0.72, 0.86)],
    ]);
    add('e', &[&[(0.26, 0.62), (0.73, 0.60), (0.70, 0.45), (0.52, 0.38), (0.32, 0.45), (0.25, 0.64), (0.35, 0.82), (0.58, 0.86), (0.74, 0.78)]]);
    add('f', &[&[(0.68, 0.18), (0.54, 0.13), (0.43, 0.24), (0.42, 0.86)], &[(0.26, 0.44), (0.66, 0.44)]]);
    add('g', &[
        &[(0.70, 0.49), (0.54, 0.39), (0.34, 0.44), (0.26, 0.61), (0.35, 0.78), (0.55, 0.80), (0.70, 0.68)],
        &[(0.71, 0.40), (0.71, 0.86), (0.62, 0.96), (0.42, 0.98), (0.28, 0.92)],
    ]);
    add('h', &[
        &[(0.26, 0.14), (0.26, 0.86)],
        &[(0.27, 0.54), (0.44, 0.40), (0.64, 0.42), (0.73, 0.57), (0.73, 0.86)],
    ]);
    add('i', &[&[(0.50, 0.41), (0.50, 0.85)], &[(0.49, 0.22), (0.51, 0.26)]]);
    add('j', &[&[(0.56, 0.41), (0.56, 0.86), (0.48, 0.96), (0.34, 0.96)], &[(0.55, 0.22), (0.57, 0.26)]]);
    add('k', &[&[(0.27, 0.14), (0.27, 0.86)], &[(0.71, 0.41), (0.28, 0.65)], &[(0.42, 0.57), (0.74, 0.86)]]);
    add('l', &[&[(0.49, 0.14), (0.49, 0.80), (0.55, 0.86)]]);
    add('m', &[
        &[(0.16, 0.40), (0.16, 0.86)],
        &[(0.17, 0.52), (0.31, 0.40), (0.45, 0.44), (0.50, 0.58), (0.50, 0.86)],
        &[(0.51, 0.52), (0.65, 0.40), (0.79, 0.44), (0.84, 0.58), (0.84, 0.86)],
    ]);
    add('n', &[
        &[(0.27, 0.40), (0.27, 0.86)],
        &[(0.28, 0.54), (0.45, 0.40), (0.65, 0.42), (0.73, 0.57), (0.73, 0.86)],
    ]);
    add('o', &[&[(0.50, 0.39), (0.30, 0.46), (0.24, 0.63), (0.32, 0.81), (0.50, 0.86), (0.69, 0.80), (0.76, 0.63), (0.68, 0.45), (0.50, 0.39)]]);
    add('p', &[
        &[(0.27, 0.40), (0.27, 0.98)],
        &[(0.27, 0.51), (0.45, 0.40), (0.67, 0.44), (0.75, 0.62), (0.65, 0.80), (0.44, 0.84), (0.27, 0.74)],
    ]);
    add('q', &[
        &[(0.71, 0.50), (0.54, 0.40), (0.33, 0.44), (0.25, 0.62), (0.34, 0.80), (0.55, 0.84), (0.71, 0.73)],
        &[(0.72, 0.40), (0.72, 0.98)],
    ]);
    add('r', &[&[(0.32, 0.40), (0.32, 0.86)], &[(0.33, 0.56), (0.48, 0.42), (0.68, 0.41)]]);
    add('s', &[&[(0.71, 0.47), (0.54, 0.39), (0.34, 0.43), (0.29, 0.54), (0.42, 0.61), (0.65, 0.66), (0.72, 0.77), (0.58, 0.86), (0.36, 0.85), (0.26, 0.78)]]);
    add('t', &[&[(0.47, 0.21), (0.47, 0.78), (0.56, 0.86), (0.68, 0.84)], &[(0.30, 0.42), (0.67, 0.42)]]);
    add('u', &[&[(0.27, 0.40), (0.27, 0.71), (0.37, 0.84), (0.54, 0.84), (0.70, 0.72)], &[(0.72, 0.40), (0.72, 0.86)]]);
    add('v', &[&[(0.24, 0.40), (0.50, 0.86), (0.76, 0.40)]]);
    add('w', &[&[(0.16, 0.40), (0.32, 0.86), (0.50, 0.54), (0.68, 0.86), (0.84, 0.40)]]);
    add('x', &[&[(0.26, 0.41), (0.74, 0.85)], &[(0.74, 0.41), (0.26, 0.85)]]);
    add('y', &[&[(0.25, 0.40), (0.50, 0.82)], &[(0.75, 0.40), (0.45, 0.94), (0.32, 0.98)]]);
    add('z', &[&[(0.26, 0.41), (0.74, 0.41), (0.26, 0.85), (0.74, 0.85)]]);

    // Digits 0-9
    add('0', &[&[(0.50, 0.15), (0.30, 0.24), (0.24, 0.50), (0.31, 0.77), (0.50, 0.86), (0.70, 0.77), (0.76, 0.50), (0.69, 0.24), (0.50, 0.15)]]);
    add('1', &[&[(0.36, 0.28), (0.52, 0.15), (0.52, 0.86)]]);
    add('2', &[&[(0.27, 0.30), (0.42, 0.16), (0.64, 0.17), (0.74, 0.32), (0.64, 0.52), (0.25, 0.85), (0.76, 0.85)]]);
    add('3', &[&[(0.28, 0.24), (0.48, 0.15), (0.69, 0.22), (0.71, 0.38), (0.48, 0.49), (0.72, 0.58), (0.74, 0.76), (0.54, 0.86), (0.28, 0.80)]]);
    add('4', &[&[(0.64, 0.86), (0.64, 0.15), (0.22, 0.64), (0.79, 0.64)]]);
    add('5', &[&[(0.73, 0.16), (0.31, 0.16), (0.28, 0.48), (0.54, 0.43), (0.74, 0.54), (0.74, 0.74), (0.54, 0.86), (0.28, 0.81)]]);
    add('6', &[&[(0.69, 0.22), (0.50, 0.15), (0.31, 0.32), (0.25, 0.60), (0.34, 0.82), (0.56, 0.86), (0.74, 0.74), (0.72, 0.54), (0.52, 0.46), (0.28, 0.56)]]);
    add('7', &[&[(0.24, 0.16), (0.76, 0.16), (0.40, 0.86)]]);
    add('8', &[&[(0.50, 0.48), (0.31, 0.38), (0.30, 0.22), (0.50, 0.15), (0.70, 0.22), (0.69, 0.38), (0.50, 0.48), (0.26, 0.60), (0.28, 0.78), (0.50, 0.86), (0.73, 0.78), (0.74, 0.60), (0.50, 0.48)]]);
    add('9', &[&[(0.72, 0.42), (0.54, 0.52), (0.32, 0.48), (0.26, 0.32), (0.36, 0.17), (0.58, 0.16), (0.73, 0.32), (0.72, 0.62), (0.58, 0.82), (0.34, 0.86)]]);

    // Common Latin & CJK punctuation
    add('-', &[&[(0.24, 0.54), (0.76, 0.54)]]);
    add('—', &[&[(0.12, 0.54), (0.88, 0.54)]]);
    add('–', &[&[(0.18, 0.54), (0.82, 0.54)]]);
    add('~', &[&[(0.18, 0.56), (0.36, 0.44), (0.64, 0.64), (0.82, 0.50)]]);
    add('～', &[&[(0.14, 0.56), (0.35, 0.44), (0.65, 0.64), (0.86, 0.50)]]);
    add('(', &[&[(0.64, 0.14), (0.44, 0.34), (0.40, 0.54), (0.46, 0.74), (0.64, 0.90)]]);
    add(')', &[&[(0.36, 0.14), (0.56, 0.34), (0.60, 0.54), (0.54, 0.74), (0.36, 0.90)]]);
    add('（', &[&[(0.66, 0.14), (0.44, 0.34), (0.40, 0.54), (0.46, 0.74), (0.66, 0.90)]]);
    add('）', &[&[(0.34, 0.14), (0.56, 0.34), (0.60, 0.54), (0.54, 0.74), (0.34, 0.90)]]);
    add('.', &[&[(0.47, 0.80), (0.52, 0.84)]]);
    add('…', &[&[(0.18, 0.55), (0.22, 0.58)], &[(0.48, 0.55), (0.52, 0.58)], &[(0.78, 0.55), (0.82, 0.58)]]);
    add('·', &[&[(0.47, 0.50), (0.53, 0.54)]]);
    add('。', &[&[(0.50, 0.68), (0.38, 0.76), (0.44, 0.88), (0.58, 0.84), (0.56, 0.71), (0.50, 0.68)]]);
    add(',', &[&[(0.52, 0.76), (0.44, 0.92)]]);
    add('，', &[&[(0.54, 0.74), (0.42, 0.92)]]);
    add('、', &[&[(0.44, 0.72), (0.58, 0.86)]]);
    add('\'', &[&[(0.52, 0.18), (0.46, 0.36)]]);
    add('’', &[&[(0.52, 0.18), (0.46, 0.36)]]);
    add('"', &[&[(0.38, 0.18), (0.36, 0.36)], &[(0.62, 0.18), (0.60, 0.36)]]);
    add('!', &[&[(0.50, 0.16), (0.50, 0.66)], &[(0.49, 0.81), (0.51, 0.86)]]);
    add('！', &[&[(0.50, 0.16), (0.50, 0.66)], &[(0.49, 0.81), (0.51, 0.86)]]);
    add('?', &[&[(0.30, 0.30), (0.46, 0.16), (0.68, 0.20), (0.72, 0.36), (0.52, 0.52), (0.50, 0.66)], &[(0.49, 0.81), (0.51, 0.86)]]);
    add('？', &[&[(0.30, 0.30), (0.46, 0.16), (0.68, 0.20), (0.72, 0.36), (0.52, 0.52), (0.50, 0.66)], &[(0.49, 0.81), (0.51, 0.86)]]);
    add(':', &[&[(0.49, 0.38), (0.51, 0.42)], &[(0.49, 0.76), (0.51, 0.80)]]);
    add('：', &[&[(0.49, 0.38), (0.51, 0.42)], &[(0.49, 0.76), (0.51, 0.80)]]);
    add('/', &[&[(0.72, 0.16), (0.28, 0.86)]]);
    add('&', &[&[(0.74, 0.84), (0.34, 0.44), (0.34, 0.24), (0.50, 0.16), (0.62, 0.26), (0.52, 0.44), (0.26, 0.64), (0.32, 0.82), (0.54, 0.84), (0.76, 0.56)]]);
    add('「', &[&[(0.66, 0.20), (0.32, 0.20), (0.32, 0.56)]]);
    add('」', &[&[(0.68, 0.44), (0.68, 0.82), (0.34, 0.82)]]);

    map
}

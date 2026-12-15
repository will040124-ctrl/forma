//! Folia-inspired `Nebbia` (雾笺) stroke-by-stroke fog handwriting engine.
//!
//! Loads AnimCJK stroke-order medians (`nebbia-strokes.bin.gz`) in the background
//! for Chinese/Japanese glyphs, provides a natural stroke-order handwritten vector
//! table for Latin/digits/punctuation, lays out lyrics organically across the
//! steamed-up windowpane, and rasterizes progressive per-stroke wiped-fog masks
//! plus wet edge beads and vertical gravity drips into the D3D11 Nebbia shader.

use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Once, OnceLock};

use flate2::read::GzDecoder;
use forma_gpu::NebbiaDrop;

use crate::lyrics_page::{LoadedLine, LoadedLyrics};

/// Maximum dynamic stroke-edge beads and letter gravity drips emitted per frame.
pub const MAX_INK_DROPS: usize = 160;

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
    fn from_polylines(polys: Vec<Vec<(f32, f32)>>) -> Option<Self> {
        let strokes: Vec<Stroke> = polys.into_iter().filter_map(Stroke::from_points).collect();
        let total: f32 = strokes.iter().map(|s| s.len).sum();
        (!strokes.is_empty() && total > 0.005).then_some(Self { strokes, total })
    }
}

/* ══════════════════════════ AnimCJK NBST Loader ══════════════════════════ */

const STROKES_FILENAME: &str = "nebbia-strokes.bin.gz";
const MAX_DECODED_GLYPHS: usize = 256;

static STROKES_EPOCH: AtomicU64 = AtomicU64::new(0);
const BUNDLED_STROKES: &[u8] =
    include_bytes!("../../../vendor/folia-rust/assets/nebbia/nebbia-strokes.bin.gz");

/// Memory-compact lazy index over decompressed `NBST` stroke data (~2 MB flat
/// instead of expanding 11,000+ characters into subdivided polylines).
pub struct NbstIndex {
    data: Vec<u8>,
    offsets: HashMap<char, u32>,
    cache: HashMap<char, Arc<GlyphInk>>,
}

impl NbstIndex {
    pub fn len(&self) -> usize {
        self.offsets.len()
    }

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

fn load_strokes(override_path: Option<&Path>) -> Option<NbstIndex> {
    let file = override_path.and_then(|path| File::open(path).ok());
    file.and_then(|f| read_strokes(f).ok())
        .or_else(|| read_strokes(BUNDLED_STROKES).ok())
}

fn read_strokes(source: impl Read) -> Result<NbstIndex, String> {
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

fn index_nbst(data: Vec<u8>) -> Result<NbstIndex, String> {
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

fn catmull_rom(pts: &[(f32, f32)], subdivisions: usize) -> Vec<(f32, f32)> {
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
                    matches!(v.to_string_lossy().to_ascii_lowercase().as_str(), "off" | "0" | "false")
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
            '‘' => '\'',
            _ => return None,
        };
        table.get(&ascii)
    })
}

/// Keep a line in one renderer. A missing character must never be replaced by
/// invented strokes, or leave holes in an otherwise legible line.
pub fn can_write_line(text: &str) -> bool {
    let guard = cjk_store().lock().unwrap_or_else(|e| e.into_inner());
    text.chars().all(|ch| {
        ch.is_whitespace()
            || handwritten(ch).is_some()
            || guard.as_ref().is_some_and(|index| index.contains_key(&ch))
    })
}

pub fn glyph_ink(ch: char) -> Option<Arc<GlyphInk>> {
    if let Some(ink) = handwritten(ch) {
        return Some(Arc::clone(ink));
    }
    cjk_store().lock().unwrap_or_else(|e| e.into_inner()).as_mut()?.get(ch)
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

/* ══════════════════ Organic Fog-Glass Layout & Scene ══════════════════ */

#[derive(Clone, Copy)]
struct Rng(u32);

impl Rng {
    fn next_f32(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x6d2b_79f5);
        let mut t = (self.0 ^ (self.0 >> 15)).wrapping_mul(1 | self.0);
        t = t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61 | t)) ^ t;
        ((t ^ (t >> 14)) as f64 / 4_294_967_296.0) as f32
    }

    fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.next_f32()
    }
}

#[derive(Clone)]
struct DripSpec {
    /// Arc length along stroke where the drip forms.
    at_s: f32,
    /// Delay after stroke finishes before gravity breaks it loose.
    delay: f64,
    /// Falling speed (in viewport-height units / sec).
    speed: f32,
    /// Maximum vertical travel distance (in viewport-height units).
    travel: f32,
    /// Bead radius (in viewport-height units).
    radius: f32,
}

#[derive(Clone)]
struct PlacedChar {
    /// Cached stroke ink resolved at scene-build time (0 per-frame mutex locks).
    ink: Option<Arc<GlyphInk>>,
    /// Centre position in normalized canvas coordinates (`0..1`).
    nx: f32,
    ny: f32,
    /// Character box size in viewport-height fraction (`0.05..0.18`).
    size_vh: f32,
    /// Gentle hand-written tilt in radians.
    rot: f32,
    /// When the finger begins writing this character.
    start: f64,
    /// Duration to write all strokes of this character.
    write_dur: f64,
    /// Deterministic stroke-edge bead seed.
    seed: f32,
    /// Optional gravity drip hanging from one of this character's strokes.
    drip: Option<(usize, DripSpec)>,
}

#[derive(Clone)]
struct PlacedLine {
    start: f64,
    fog_at: f64,
    chars: Vec<PlacedChar>,
    /// Normalized bounding box `[x0, y0, x1, y1]` for overlap avoidance.
    rect: [f32; 4],
}

/// Cached organic windowpane layout for one song.
pub struct NebbiaScene {
    lyrics_ptr: usize,
    line_count: usize,
    aspect_key: u32,
    lines: Vec<PlacedLine>,
    latest_fog: Vec<f64>,
}

fn lyrics_hash(lyrics: &LoadedLyrics) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325_u64;
    for line in &lyrics.lines {
        h = h.wrapping_mul(0x0000_0100_0000_01b3) ^ line.start.to_bits();
        for b in line.text.bytes() {
            h = h.wrapping_mul(0x0000_0100_0000_01b3) ^ u64::from(b);
        }
    }
    h
}

fn char_advance_em(ch: char) -> f32 {
    if ch.is_whitespace() {
        0.42
    } else if ch.is_ascii_alphanumeric() {
        if matches!(ch, 'i' | 'l' | 'I' | '1' | 'j' | 't' | 'f') {
            0.46
        } else if matches!(ch, 'm' | 'w' | 'M' | 'W') {
            0.84
        } else if ch.is_ascii_uppercase() {
            0.72
        } else {
            0.62
        }
    } else if ch.is_ascii() {
        0.50
    } else {
        0.96
    }
}

fn split_line_chunks(chars: &[char]) -> Vec<std::ops::Range<usize>> {
    if chars.is_empty() {
        return Vec::new();
    }
    // Split long lines organically at spaces or punctuation into 1–3 handwritten rows.
    let total_em: f32 = chars.iter().map(|&c| char_advance_em(c)).sum();
    if total_em <= 9.5 || chars.len() <= 8 {
        return std::iter::once(0..chars.len()).collect();
    }
    let target_rows = if total_em > 18.0 && chars.len() >= 18 { 3 } else { 2 };
    let mut split_points = Vec::with_capacity(target_rows - 1);
    for r in 1..target_rows {
        let ideal = (chars.len() * r) / target_rows;
        let lo = split_points.last().copied().unwrap_or(0) + 2;
        let hi = chars.len().saturating_sub(2 * (target_rows - r));
        if lo >= hi {
            break;
        }
        let mut best = ideal.clamp(lo, hi);
        let mut best_dist = usize::MAX;
        for i in lo..hi {
            let c = chars[i];
            if c.is_whitespace() || matches!(c, ',' | '，' | '、' | '-' | '—' | '(' | '（' | '·' | ' ') {
                let d = i.abs_diff(ideal);
                if d < best_dist {
                    best_dist = d;
                    best = (i + 1).min(hi);
                }
            }
        }
        split_points.push(best);
    }
    let mut boundaries = Vec::with_capacity(split_points.len() + 2);
    boundaries.push(0);
    boundaries.extend(split_points);
    boundaries.push(chars.len());
    boundaries.windows(2)
        .map(|pair| pair[0]..pair[1])
        .map(|mut row| {
            while row.start < row.end && chars[row.start].is_whitespace() {
                row.start += 1;
            }
            while row.start < row.end && chars[row.end - 1].is_whitespace() {
                row.end -= 1;
            }
            row
        })
        .filter(|row| !row.is_empty())
        .collect()
}

fn build_char_timings(line: &LoadedLine, chars: &[char]) -> Vec<(f64, f64)> {
    let words = line.words.iter().flat_map(|(start, end, text)| {
        let count = text.chars().filter(|ch| !ch.is_whitespace()).count().max(1);
        let step = (end - start).max(0.001) / count as f64;
        text.chars().filter(|ch| !ch.is_whitespace()).enumerate().map(move |(index, ch)| {
            (ch, (*start + step * index as f64, step.min(0.78)))
        })
    });
    // Follow the canonical line's spacing even when the timed source omits spaces
    // between words. Fall back to line timing if the two texts differ.
    let mut words = words.peekable();
    let timings = chars.iter().map(|&ch| {
        if ch.is_whitespace() {
            Some((0.0, 0.0))
        } else {
            words.next().filter(|&(word_char, _)| word_char == ch).map(|(_, timing)| timing)
        }
    }).collect::<Option<Vec<_>>>();
    if let Some(timings) = timings && words.peek().is_none() {
        return timings;
    }

    let count = chars.iter().filter(|ch| !ch.is_whitespace()).count().max(1);
    let step = (line.end - line.start).max(0.45) * 0.88 / count as f64;
    let mut index = 0;
    chars.iter().map(|ch| {
        if ch.is_whitespace() {
            return (0.0, 0.0);
        }
        let start = line.start + step * index as f64;
        index += 1;
        (start, (step * 1.18).clamp(0.18, 0.82))
    }).collect()
}

fn rect_overlap_area(a: [f32; 4], b: [f32; 4]) -> f32 {
    let ox = (a[2].min(b[2]) - a[0].max(b[0])).max(0.0);
    let oy = (a[3].min(b[3]) - a[1].max(b[1])).max(0.0);
    ox * oy
}

impl NebbiaScene {
    pub fn build(lyrics: &LoadedLyrics, aspect: f32) -> Self {
        let aspect = aspect.clamp(0.6, 3.0);
        let hash = lyrics_hash(lyrics);
        let mut rng = Rng((hash as u32) ^ ((hash >> 32) as u32) ^ 0x9e37_79b9);
        let mut placed_lines: Vec<PlacedLine> = Vec::with_capacity(lyrics.lines.len());

        // Expressive organic glass zones (upper-left hero, upper-right, mid-center, mid-left, lower-mid)
        let anchor_bands: [(f32, f32); 7] = [
            (0.32, 0.25),
            (0.56, 0.42),
            (0.46, 0.62),
            (0.64, 0.27),
            (0.36, 0.48),
            (0.52, 0.32),
            (0.42, 0.68),
        ];

        for (li, line) in lyrics.lines.iter().enumerate() {
            let chars: Vec<char> = line.text.chars().collect();
            let chunks = split_line_chunks(&chars);
            if chunks.is_empty() {
                continue;
            }
            let next_start = lyrics
                .lines
                .get(li + 1)
                .map_or(line.end + 8.0, |n| n.start);
            let fog_at = next_start.min(line.end + 5.5) + 1.8;

            // Varied expressive scale: short or chorus phrases become bold handwritten hero lines.
            let char_total = line.text.chars().filter(|c| !c.is_whitespace()).count();
            let base_vh = if line.is_chorus || char_total <= 5 {
                rng.range(0.118, 0.148)
            } else if char_total <= 12 {
                rng.range(0.088, 0.112)
            } else {
                rng.range(0.068, 0.088)
            };

            // Keep a cursive Latin word joined. Give the brush more room on
            // a sustained ideograph and lift it lightly over small particles.
            let timings = build_char_timings(line, &chars);
            let mut pressure = vec![1.0_f32; chars.len()];
            for row in &chunks {
                let mut peak = None;
                let mut best = 0.;
                for i in row.clone() {
                    let c = chars[i];
                    if "的了和着与のはにをへが".contains(c) {
                        pressure[i] = 0.83;
                    } else if matches!(c, '一'..='鿿' | 'ァ'..='ヺ') {
                        let score = timings[i].1 + if "海风光雨雪花明梦夜空".contains(c) { 0.23 } else { 0. };
                        if score > best {
                            best = score;
                            peak = Some(i);
                        }
                    }
                }
                if let Some(i) = peak {
                    pressure[i] = if line.is_chorus { 1.22 } else { 1.15 };
                }
            }
            // Measure row widths in normalized x units (vh / aspect).
            let mut max_row_w = 0.0_f32;
            let row_em_widths: Vec<f32> = chunks
                .iter()
                .map(|row| {
                    let w: f32 = row.clone().map(|i| char_advance_em(chars[i]) * pressure[i]).sum();
                    max_row_w = max_row_w.max(w);
                    w
                })
                .collect();
            // Fit comfortably within 76% of viewport width without overflowing.
            let fit_scale = ((0.76 * aspect) / (max_row_w * base_vh).max(0.01)).min(1.0);
            let size_vh = (base_vh * fit_scale).clamp(0.036, 0.155);
            let block_w = (max_row_w * size_vh / aspect).clamp(0.10, 0.80);
            let block_h = (chunks.len() as f32 * size_vh * 1.44).clamp(0.08, 0.44);

            // Pick a glass position that minimizes overlap with still-visible recent lines.
            let mut best_cx = 0.5_f32;
            let mut best_cy = 0.44_f32;
            let mut best_rect = [0.1, 0.2, 0.9, 0.5];
            let mut best_cost = f32::INFINITY;
            for cand in 0..7 {
                let (ax, ay) = anchor_bands[(li + cand) % anchor_bands.len()];
                let jx = rng.range(-0.07, 0.07);
                let jy = rng.range(-0.045, 0.045);
                let min_cx = (0.09 + block_w * 0.5).min(0.5);
                let max_cx = (0.91 - block_w * 0.5).max(0.5);
                let cx = (ax + jx).clamp(min_cx, max_cx);
                let min_cy = (0.14 + block_h * 0.5).min(0.45);
                let max_cy = (0.76 - block_h * 0.5).max(0.46);
                let cy = (ay + jy).clamp(min_cy, max_cy);
                let rect = [
                    cx - block_w * 0.55,
                    cy - block_h * 0.58,
                    cx + block_w * 0.55,
                    cy + block_h * 0.58,
                ];
                let mut cost = (cand as f32) * 0.002;
                for prev in placed_lines.iter().rev().take(8) {
                    if prev.fog_at + 10.0 > line.start {
                        cost += rect_overlap_area(rect, prev.rect) * 24.0;
                    }
                }
                if cost < best_cost {
                    best_cost = cost;
                    best_cx = cx;
                    best_cy = cy;
                    best_rect = rect;
                }
            }
            // If any still-visible earlier line overlaps the chosen zone, accelerate its
            // re-fogging so it clears cleanly before this new lyric writes over it.
            for prev in placed_lines.iter_mut().rev().take(8) {
                if prev.fog_at + 8.0 > line.start && rect_overlap_area(best_rect, prev.rect) > 0.002 {
                    prev.fog_at = prev.fog_at.min((line.start - 0.5).max(prev.start + 0.4));
                }
            }

            let line_tilt = rng.range(-0.045, 0.045);
            let mut placed_chars = Vec::new();
            let mut min_x = 1.0_f32;
            let mut min_y = 1.0_f32;
            let mut max_x = 0.0_f32;
            let mut max_y = 0.0_f32;

            for (ri, (row, &row_em)) in chunks.iter().zip(&row_em_widths).enumerate()
            {
                let row_vh = size_vh * if ri == 0 { 1.0 } else { 0.88 };
                let row_w = row_em * row_vh / aspect;
                let row_offset_x = if chunks.len() > 1 {
                    if ri == 0 { -0.025 } else { 0.035 }
                } else {
                    0.0
                };
                let start_x = (best_cx + row_offset_x - row_w * 0.5).clamp(0.08, (0.92 - row_w).max(0.08));
                let row_y = best_cy
                    + (ri as f32 - (chunks.len() as f32 - 1.0) * 0.5) * (size_vh * 1.44);
                let mut cursor_x = start_x;
                for (ci, (&ch, &(cs, cd))) in chars[row.clone()].iter().zip(&timings[row.clone()]).enumerate() {
                    let strength = pressure[row.start + ci];
                    let adv = char_advance_em(ch) * row_vh * strength / aspect;
                    if ch.is_whitespace() {
                        cursor_x += adv;
                        continue;
                    }
                    let char_scale = row_vh * strength * rng.range(0.94, 1.08);
                    let nx = cursor_x + adv * 0.5;
                    let ny = row_y - row_vh * (strength - 1.) * 0.28 + (nx - best_cx) * line_tilt + rng.range(-0.008, 0.008);
                    let rot = line_tilt + rng.range(-0.075, 0.075);
                    let seed = rng.next_f32();
                    let drip = if rng.next_f32() < 0.15 {
                        Some((
                            ci % 3,
                            DripSpec {
                                at_s: rng.range(0.45, 0.96),
                                delay: f64::from(rng.range(0.35, 1.45)),
                                speed: rng.range(0.038, 0.082),
                                travel: rng.range(0.055, 0.15),
                                radius: rng.range(0.0030, 0.0054),
                            },
                        ))
                    } else {
                        None
                    };
                    min_x = min_x.min(nx - char_scale * 0.5 / aspect);
                    max_x = max_x.max(nx + char_scale * 0.5 / aspect);
                    min_y = min_y.min(ny - char_scale * 0.5);
                    max_y = max_y.max(ny + char_scale * 0.5);
                    placed_chars.push(PlacedChar {
                        ink: glyph_ink(ch),
                        nx,
                        ny,
                        size_vh: char_scale,
                        rot,
                        start: cs,
                        write_dur: cd,
                        seed,
                        drip,
                    });
                    cursor_x += adv * rng.range(0.95, 1.05);
                }
            }

            if !placed_chars.is_empty() && placed_chars.iter().all(|ch| ch.ink.is_some()) {
                placed_lines.push(PlacedLine {
                    start: line.start,
                    fog_at,
                    chars: placed_chars,
                    rect: [min_x, min_y, max_x, max_y],
                });
            }
        }

        let latest_fog = placed_lines.iter().scan(f64::NEG_INFINITY, |latest, line| {
            *latest = latest.max(line.fog_at);
            Some(*latest)
        }).collect();
        Self {
            lyrics_ptr: lyrics as *const LoadedLyrics as usize,
            line_count: lyrics.lines.len(),
            aspect_key: (aspect * 100.0).round() as u32,
            lines: placed_lines,
            latest_fog,
        }
    }

    pub fn matches(&self, lyrics: &LoadedLyrics, aspect: f32) -> bool {
        self.lyrics_ptr == (lyrics as *const LoadedLyrics as usize)
            && self.line_count == lyrics.lines.len()
            && self.aspect_key == (aspect.clamp(0.6, 3.0) * 100.0).round() as u32
    }
}

/* ══════════════════ Fast 3-Layer Capsule Wipe Mask Painter ══════════════════ */

/// Reusable CPU rasterizer producing the R8 wiped-fog mask + live stroke beads/drips.
pub struct NebbiaPainter {
    scene: Option<NebbiaScene>,
    mask: Vec<u8>,
    drops: Vec<NebbiaDrop>,
    width: u32,
    height: u32,
    last_epoch: u64,
    spot_pos: [f32; 2],
    spot_intensity: f32,
}

impl Default for NebbiaPainter {
    fn default() -> Self {
        Self {
            scene: None,
            mask: Vec::new(),
            drops: Vec::with_capacity(MAX_INK_DROPS),
            width: 0,
            height: 0,
            last_epoch: 0,
            spot_pos: [0.5, 0.42],
            spot_intensity: 0.0,
        }
    }
}

fn smoothstep01(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl NebbiaPainter {
    /// Frees the CPU mask buffer and cached layout when leaving Nebbia mode.
    pub fn clear(&mut self) {
        self.scene = None;
        self.mask = Vec::new();
        self.drops = Vec::new();
        self.width = 0;
        self.height = 0;
        self.spot_pos = [0.5, 0.42];
        self.spot_intensity = 0.0;
        if let Some(index) = cjk_store().lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            index.cache = HashMap::new();
        }
    }

    /// Updates the wiped-fog R8 mask, dynamic stroke beads/drips, and writing spotlight
    /// for `(lyrics, time, fog_recovery)` at `(width, height)`.
    pub fn render_frame(
        &mut self,
        lyrics: &LoadedLyrics,
        time: f64,
        fog_recovery: f32,
        width: u32,
        height: u32,
    ) -> (&[u8], &[NebbiaDrop], [f32; 4]) {
        warm_strokes();
        let aspect = width as f32 / height.max(1) as f32;
        let epoch = strokes_epoch();
        if self.scene.as_ref().is_none_or(|s| !s.matches(lyrics, aspect)) || self.last_epoch != epoch
        {
            self.scene = Some(NebbiaScene::build(lyrics, aspect));
            self.last_epoch = epoch;
        }

        let len = (width as usize).saturating_mul(height as usize);
        if self.width != width || self.height != height || self.mask.len() != len {
            self.mask.resize(len, 0);
            self.width = width;
            self.height = height;
        }
        self.mask.fill(0);
        self.drops.clear();

        let refog = f64::from(fog_recovery.clamp(3.0, 16.0));
        let w_f = width as f32;
        let h_f = height as f32;
        let mut active_tip: Option<(f32, f32)> = None;

        if let Some(scene) = &self.scene {
            let end = scene.lines.partition_point(|line| line.start <= time + 0.05);
            let oldest = time - 2.8 - refog * 2.2;
            let start = scene.latest_fog[..end].partition_point(|&fog_at| fog_at <= oldest);
            for line in &scene.lines[start..end] {
                // Smooth condensation re-fogging after the line finishes.
                let refog_t = ((time - line.fog_at) / refog).clamp(0.0, 1.0);
                let clarity = (1.0 - smoothstep01(refog_t)) as f32;
                let bead_vis = (1.0 - smoothstep01((time - line.fog_at - 2.8) / (refog * 2.2))) as f32;
                if clarity <= 0.008 && bead_vis <= 0.015 {
                    continue;
                }

                for c in &line.chars {
                    if time < c.start {
                        continue;
                    }
                    let Some(ink) = c.ink.as_ref() else {
                        continue;
                    };
                    let stroke_count = ink.strokes.len();
                    let gap = 0.036_f64.min(c.write_dur * 0.20 / stroke_count.max(1) as f64);
                    let ink_time = (c.write_dur - gap * (stroke_count.saturating_sub(1) as f64))
                        .max(0.001);
                    let mut local = time - c.start;

                    let size_px = c.size_vh * h_f;
                    // Keep complex multi-stroke kanji legible by gently thinning their finger width.
                    let thin = (6.0 / stroke_count.max(1) as f32).sqrt().clamp(0.50, 1.0);
                    let small = (size_px / 96.0).clamp(0.58, 1.0);
                    let stroke_px = (size_px * 0.084 * thin * small).clamp(1.55, 12.0);

                    let cx = c.nx * w_f;
                    let cy = c.ny * h_f;
                    let (sn, cs) = c.rot.sin_cos();
                    let to_px = |ex: f32, ey: f32| -> (f32, f32) {
                        let lx = (ex - 0.5) * size_px;
                        let ly = (ey - 0.5) * size_px;
                        (cx + lx * cs - ly * sn, cy + lx * sn + ly * cs)
                    };

                    for (si, st) in ink.strokes.iter().enumerate() {
                        if local <= 0.0 {
                            break;
                        }
                        let dur = (ink_time * f64::from(st.len / ink.total)).max(0.0001);
                        let p = (local / dur).clamp(0.0, 1.0);
                        let drawn = ((p * 0.4 + smoothstep01(p) * 0.6) as f32) * st.len;

                        if clarity > 0.008 && drawn > 0.001 {
                            paint_partial_stroke(
                                &mut self.mask,
                                width,
                                height,
                                st,
                                drawn,
                                stroke_px,
                                clarity,
                                &to_px,
                            );
                        }

                        // Track the actively moving finger tip for the warm backlit halo!
                        if p > 0.0 && p < 1.0 {
                            let [tx, ty, _, _] = st.point_at(drawn);
                            let (px_x, px_y) = to_px(tx, ty);
                            active_tip = Some((px_x / w_f, px_y / h_f));
                        }

                        // Emit glistening stroke-edge water beads along larger characters.
                        if bead_vis > 0.08 && self.drops.len() < MAX_INK_DROPS && size_px >= 28.0 {
                            let bead_s = st.len * (0.28 + 0.56 * ((c.seed * 7.3 + si as f32 * 1.9).fract()));
                            if drawn >= bead_s && (c.seed * 17.1 + si as f32 * 0.39).fract() < 0.37 {
                                let [bx, by, nx, ny] = st.point_at(bead_s);
                                let side = if (si & 1) == 0 { 1.0 } else { -1.0 };
                                let off = (stroke_px * 0.48) / size_px.max(1.0);
                                let (px_x, px_y) = to_px(bx + nx * off * side, by + ny * off * side);
                                let r_vh = (0.0019 + 0.0017 * c.seed) * (0.55 + 0.45 * bead_vis);
                                self.drops.push(NebbiaDrop {
                                    shape: [px_x / w_f, px_y / h_f, r_vh, 1.06],
                                    trail: [0.0; 4],
                                });
                            }
                        }

                        // Emit a vertical gravity drip rolling down from finished strokes!
                        if let Some((drip_si, ref drip)) = c.drip
                            && si == (drip_si % stroke_count)
                            && p >= 1.0
                            && bead_vis > 0.05
                            && self.drops.len() < MAX_INK_DROPS
                        {
                            let after = local - dur;
                            if after > drip.delay {
                                let fall_t = (after - drip.delay) as f32;
                                let dist = (fall_t * drip.speed * (0.45 + 0.55 * (fall_t * 0.6).min(1.0)))
                                    .min(drip.travel);
                                let [dx0, dy0, _, _] = st.point_at(st.len * drip.at_s);
                                let (px_x, px_y) = to_px(dx0, dy0);
                                let start_y = px_y / h_f;
                                let cur_y = (start_y + dist).min(0.96);
                                let base_x = px_x / w_f;
                                let wobble = 0.0022 * (cur_y * 28.0 + c.seed * 19.0).sin();
                                let moving = dist < drip.travel * 0.99;
                                let fade_age = if moving {
                                    0.0
                                } else {
                                    (fall_t - drip.travel / drip.speed.max(0.01)).max(0.0)
                                };
                                self.drops.push(NebbiaDrop {
                                    shape: [
                                        (base_x + wobble).clamp(0.02, 0.98),
                                        cur_y,
                                        drip.radius * (0.55 + 0.45 * bead_vis),
                                        if moving { 1.38 } else { 1.08 },
                                    ],
                                    trail: [start_y, fall_t.max(0.01), fade_age, base_x],
                                });
                            }
                        }

                        local -= dur + gap;
                    }
                }
            }
        }

        // Smoothly glide spotlight toward the active writing tip.
        if let Some((tx, ty)) = active_tip {
            self.spot_pos[0] += (tx - self.spot_pos[0]) * 0.14;
            self.spot_pos[1] += (ty - self.spot_pos[1]) * 0.14;
            self.spot_intensity = (self.spot_intensity + 0.10).min(1.0);
        } else {
            self.spot_intensity = (self.spot_intensity * 0.94).max(0.18);
        }

        let spotlight = [self.spot_pos[0], self.spot_pos[1], 0.17, self.spot_intensity];
        (&self.mask, &self.drops, spotlight)
    }
}

/// Rasterizes a partial stroke polyline into the R8 mask using Folia's 3-layer soft capsule wipe.
#[allow(clippy::too_many_arguments)]
fn paint_partial_stroke(
    mask: &mut [u8],
    width: u32,
    height: u32,
    stroke: &Stroke,
    drawn: f32,
    stroke_px: f32,
    clarity: f32,
    to_px: &impl Fn(f32, f32) -> (f32, f32),
) {
    let mut prev = to_px(stroke.pts[0].0, stroke.pts[0].1);
    for i in 1..stroke.pts.len() {
        let s0 = stroke.cum[i - 1];
        let s1 = stroke.cum[i];
        if s0 >= drawn {
            break;
        }
        let next = if s1 <= drawn {
            to_px(stroke.pts[i].0, stroke.pts[i].1)
        } else {
            let k = ((drawn - s0) / (s1 - s0).max(1e-6)).clamp(0.0, 1.0);
            let ex = stroke.pts[i - 1].0 + (stroke.pts[i].0 - stroke.pts[i - 1].0) * k;
            let ey = stroke.pts[i - 1].1 + (stroke.pts[i].1 - stroke.pts[i - 1].1) * k;
            to_px(ex, ey)
        };
        let u = ((s0 + s1) * 0.5 / stroke.len.max(1e-4)).clamp(0.0, 1.0);
        // Organic calligraphic pressure tapering: slender entry/exit tips, fuller mid-stroke.
        let taper = 0.62 + 0.50 * (u * std::f32::consts::PI).sin().powf(0.55);
        raster_capsule_3layer(
            mask,
            width,
            height,
            prev.0,
            prev.1,
            next.0,
            next.1,
            stroke_px * taper,
            clarity,
        );
        prev = next;
    }
}

/// Exact Folia `fs_mask` 3-layer soft finger-wipe profile (outer mist smear + mid + crisp core).
#[allow(clippy::too_many_arguments)]
fn raster_capsule_3layer(
    mask: &mut [u8],
    width: u32,
    height: u32,
    ax: f32,
    ay: f32,
    bx: f32,
    by: f32,
    stroke_px: f32,
    clarity: f32,
) {
    let half_w = stroke_px * 0.5;
    let r_outer = half_w * 1.32 + 1.25;
    let min_x = (ax.min(bx) - r_outer).floor().max(0.0) as i32;
    let max_x = (ax.max(bx) + r_outer).ceil().min((width - 1) as f32) as i32;
    let min_y = (ay.min(by) - r_outer).floor().max(0.0) as i32;
    let max_y = (ay.max(by) + r_outer).ceil().min((height - 1) as f32) as i32;
    if min_x > max_x || min_y > max_y {
        return;
    }

    let bax = bx - ax;
    let bay = by - ay;
    let inv_ba_dot = 1.0 / (bax * bax + bay * bay).max(1e-6);
    let r_outer_sq = r_outer * r_outer;
    let w_outer = half_w * 1.30;
    let w_mid = half_w;
    let w_core = half_w * 0.62;
    let v_outer = clarity * 0.38;
    let v_mid = clarity * 0.72;
    let v_core = clarity;
    let stride = width as usize;

    for y in min_y..=max_y {
        let py = y as f32 + 0.5;
        let pay = py - ay;
        let row = y as usize * stride;
        for x in min_x..=max_x {
            let px = x as f32 + 0.5;
            let pax = px - ax;
            let h = ((pax * bax + pay * bay) * inv_ba_dot).clamp(0.0, 1.0);
            let dx = pax - bax * h;
            let dy = pay - bay * h;
            let d2 = dx * dx + dy * dy;
            if d2 >= r_outer_sq {
                continue;
            }
            let d = d2.sqrt();
            let c0 = (w_outer + 0.5 - d).clamp(0.0, 1.0);
            let c1 = (w_mid + 0.5 - d).clamp(0.0, 1.0);
            let c2 = (w_core + 0.5 - d).clamp(0.0, 1.0);
            let mut m = v_outer * c0;
            m += c1 * (v_mid - m);
            m += c2 * (v_core - m);
            let byte = (m.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            let slot = &mut mask[row + x as usize];
            if byte > *slot {
                *slot = byte;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixed_lyrics_use_the_correct_hanzi_medians() {
        wait_for_strokes();
        assert!(can_write_line("ＦＭ “打开收音机”…"));
        assert!(!can_write_line("星\u{10fffd}"));

        let lyrics = LoadedLyrics {
            word_timed: false,
            lines: vec![LoadedLine {
                start: 0.,
                end: 4.,
                text: "FM 打开收音机".into(),
                ..Default::default()
            }],
        };
        let scene = NebbiaScene::build(&lyrics, 1.6);
        let chars = &scene.lines[0].chars;
        assert_eq!(chars.len(), 7);
        let counts: Vec<_> = chars[2..].iter()
            .map(|ch| ch.ink.as_ref().map_or(0, |ink| ink.strokes.len()))
            .collect();
        assert_eq!(counts, [5, 4, 6, 9, 6], "every hanzi needs its own strokes");
    }

    fn wait_for_strokes() {
        warm_strokes();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while strokes_epoch() == 0 {
            assert!(std::time::Instant::now() < deadline, "stroke loader timed out");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    #[test]
    fn corrupt_override_uses_the_packaged_table() {
        let path = std::env::current_exe().unwrap();
        let index = load_strokes(Some(&path)).unwrap();
        assert!(index.contains_key(&'收'));
        assert!(index_nbst([b"NBST".as_slice(), &1u32.to_le_bytes(), &u32::MAX.to_le_bytes()].concat()).is_err());
    }

    #[test]
    fn unknown_characters_never_receive_invented_strokes() {
        wait_for_strokes();
        assert!(glyph_ink('\u{10fffd}').is_none());
        let lyrics = LoadedLyrics {
            word_timed: false,
            lines: vec![
                LoadedLine { start: 0., end: 1., text: "FM\u{10fffd}星".into(), ..Default::default() },
                LoadedLine { start: 1., end: 3., text: "星".into(), ..Default::default() },
            ],
        };
        let scene = NebbiaScene::build(&lyrics, 1.6);
        assert_eq!(scene.lines.len(), 1, "a partial word must never remain behind the fallback");
        assert_eq!(scene.lines[0].start, 1.);
    }

    #[test]
    fn wrapped_handwriting_keeps_word_timestamps_and_punctuation() {
        wait_for_strokes();
        let line = LoadedLine {
            start: 1.0,
            end: 10.0,
            text: "星河落进玻璃窗，雨夜仍然会唱歌".into(),
            words: vec![(1.0, 2.0, "星河落进玻璃窗，".into()), (8.0, 10.0, "雨夜仍然会唱歌".into())],
            ..Default::default()
        };
        let lyrics = LoadedLyrics { word_timed: true, lines: vec![line] };
        let scene = NebbiaScene::build(&lyrics, 1.5);
        let placed = &scene.lines[0].chars;
        assert_eq!(placed.len(), 15);
        assert_eq!(placed[8].start, 8.0);
        assert!(placed[6].start < 2.0);
    }

    #[test]
    fn ascii_handwriting_and_animcjk_decode_and_rasterize_progressively() {
        // ASCII strokes exist and have natural multi-stroke counts (K=3, h=2, F=3).
        assert_eq!(glyph_ink('K').unwrap().strokes.len(), 3);
        assert_eq!(glyph_ink('h').unwrap().strokes.len(), 2);
        assert_eq!(glyph_ink('F').unwrap().strokes.len(), 3);

        // Run even in an empty folder without a source checkout or installed assets.
        {
            let mut map = read_strokes(BUNDLED_STROKES).expect("AnimCJK NBST should decode cleanly");
            assert!(map.len() > 5000, "expected thousands of CJK stroke entries");
            assert!(map.contains_key(&'方'), "should contain 方");
            assert!(map.contains_key(&'大'), "should contain 大");
            assert!(map.contains_key(&'危'), "should contain 危");
            assert!(
                map.get('方').is_some_and(|ink| ink.strokes.len() >= 4),
                "lazy decode of 方 should yield multi-stroke ink"
            );
        }

        // Progressive stroke writing should paint strictly more mask pixels as time advances.
        let lyrics = LoadedLyrics {
            word_timed: true,
            lines: vec![LoadedLine {
                start: 1.0,
                end: 4.0,
                text: "Khalil Fong".into(),
                translation: None,
                romanization: None,
                words: vec![
                    (1.0, 2.5, "Khalil".into()),
                    (2.5, 2.6, " ".into()),
                    (2.6, 4.0, "Fong".into()),
                ],
                background: Vec::new(),
                is_chorus: true,
                ..Default::default()
            }],
        };
        let mut painter = NebbiaPainter::default();
        let (m0, _, _) = painter.render_frame(&lyrics, 0.5, 8.0, 320, 180);
        let sum0: u64 = m0.iter().map(|&v| u64::from(v)).sum();
        let (m1, _, _) = painter.render_frame(&lyrics, 1.6, 8.0, 320, 180);
        let sum1: u64 = m1.iter().map(|&v| u64::from(v)).sum();
        let (m2, _, _) = painter.render_frame(&lyrics, 3.8, 8.0, 320, 180);
        let sum2: u64 = m2.iter().map(|&v| u64::from(v)).sum();
        assert_eq!(sum0, 0, "before line starts, mask must be empty");
        assert!(sum1 > 0, "mid-writing must wipe non-zero strokes");
        assert!(sum2 > sum1, "later time must reveal more wiped strokes");
    }
}

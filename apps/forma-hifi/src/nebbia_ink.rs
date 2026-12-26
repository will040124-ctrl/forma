//! Folia-inspired `Nebbia` (雾笺) stroke-by-stroke fog handwriting engine.
//!
//! Loads AnimCJK stroke-order medians (`nebbia-strokes.bin.gz`) in the background
//! for Chinese/Japanese glyphs, provides a natural stroke-order handwritten vector
//! table for Latin/digits/punctuation, lays out lyrics organically across the
//! steamed-up windowpane, and rasterizes progressive per-stroke wiped-fog masks
//! plus wet edge beads and vertical gravity drips into the D3D11 Nebbia shader.

use forma_gpu::NebbiaDrop;
use std::sync::Arc;

#[cfg(test)]
use crate::lyric_ink::split_line_chunks;
use crate::lyric_ink::strokes::*;
use crate::lyric_ink::{self, Phrase, Reveal, cursive, timing_gap};
#[cfg(test)]
use crate::lyrics_page::LoadedLine;
use crate::lyrics_page::LoadedLyrics;

/// Maximum dynamic stroke-edge beads and letter gravity drips emitted per frame.
pub const MAX_INK_DROPS: usize = 160;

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
    silhouette: Option<Arc<lyric_ink::shapes::Silhouette>>,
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
    /// Continuous entry/exit on the primary stroke. Dots and t-bars lift.
    links: [bool; 2],
    /// Deterministic stroke-edge bead seed.
    seed: f32,
    /// Optional gravity drip hanging from one of this character's strokes.
    drip: Option<(usize, DripSpec)>,
}

#[derive(Clone)]
struct PlacedLine {
    start: f64,
    end: f64,
    clear_by: Option<f64>,
    fog_at: f64,
    chars: Vec<PlacedChar>,
    /// Normalized bounding box `[x0, y0, x1, y1]` for overlap avoidance.
    rect: [f32; 4],
}

/// Cached organic windowpane layout for one song.
pub struct NebbiaScene {
    mode: Reveal,
    lyrics_ptr: usize,
    line_count: usize,
    aspect_key: u32,
    lines: Vec<PlacedLine>,
    latest_fog: Vec<f64>,
    missing: Arc<[lyric_ink::Missing]>,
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

fn rect_overlap_area(a: [f32; 4], b: [f32; 4]) -> f32 {
    let ox = (a[2].min(b[2]) - a[0].max(b[0])).max(0.0);
    let oy = (a[3].min(b[3]) - a[1].max(b[1])).max(0.0);
    ox * oy
}

impl NebbiaScene {
    #[cfg(test)]
    pub fn build(lyrics: &LoadedLyrics, aspect: f32) -> Self {
        Self::compose(lyrics, aspect, Reveal::Auto)
    }
    fn compose(lyrics: &LoadedLyrics, aspect: f32, mode: Reveal) -> Self {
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

        let responses = lyric_ink::Responses::new(lyrics);
        let caption_bottom = match (lyrics.has_translation(), lyrics.has_romanization()) {
            (true, true) => 0.715,
            (false, false) => 0.76,
            _ => 0.74,
        };
        let mut tracks: Vec<_> = lyrics
            .lines
            .iter()
            .enumerate()
            .map(|(i, l)| (i, l, false))
            .chain(
                responses
                    .lines
                    .iter()
                    .enumerate()
                    .map(|(i, l)| (i, l, true)),
            )
            .collect();
        tracks.sort_by(|a, b| a.1.start.total_cmp(&b.1.start));
        let mut shapes = lyric_ink::shapes::Shapes::default();
        let mut missing = Vec::new();
        for (li, line, response) in tracks {
            if line.text == folia_core::INTERLUDE_TEXT {
                continue;
            }
            let phrase = Phrase::for_mode(line, mode);
            let chars: Vec<char> = phrase.cells.iter().map(|c| c.ch).collect();
            let lane = if response { responses.lane(li) } else { 0 };
            let paired = lane >= 2;
            let chunks = phrase.glass_rows_for(if paired { aspect * 0.52 } else { aspect });
            if chunks.is_empty() {
                continue;
            }
            let next_start = lyrics.lines.get(li + 1).map_or(line.end + 8.0, |n| n.start);
            let fog_at = if response {
                line.end + 0.45
            } else {
                (next_start.min(line.end + 5.5) + 1.8).max(line.end)
            };

            // Varied expressive scale: short or chorus phrases become bold handwritten hero lines.
            let char_total = chars.iter().filter(|&&c| !timing_gap(c)).count();
            let base_vh = if response {
                0.072
            } else if line.is_chorus || char_total <= 5 {
                rng.range(0.118, 0.148)
            } else if char_total <= 12 {
                rng.range(0.088, 0.112)
            } else {
                rng.range(0.068, 0.088)
            };

            // Keep a cursive Latin word joined. Give the brush more room on
            // a sustained ideograph and lift it lightly over small particles.
            let timings: Vec<_> = phrase.cells.iter().map(|c| (c.at, c.duration)).collect();
            let mut pressure = vec![1.0_f32; chars.len()];
            for row in &chunks {
                let mut peak = None;
                let mut best = 0.;
                for i in row.clone() {
                    let c = chars[i];
                    if "的了和着与のはにをへが".contains(c) {
                        pressure[i] = 0.83;
                    } else if matches!(c, '一'..='鿿' | 'ァ'..='ヺ') {
                        let score = timings[i].1
                            + if "海风光雨雪花明梦夜空".contains(c) {
                                0.23
                            } else {
                                0.
                            };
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
                    let w: f32 = row
                        .clone()
                        .map(|i| phrase.cells[i].width * pressure[i])
                        .sum();
                    max_row_w = max_row_w.max(w);
                    w
                })
                .collect();
            // A duet retains its two half-width positions even as either
            // voice enters or leaves. Single answers can use the full width.
            let available = if paired { 0.39 } else { 0.76 };
            let fit_scale = ((available * aspect) / (max_row_w * base_vh).max(0.01)).min(1.0);
            let size_vh = (base_vh * fit_scale).min(0.42 / (1.44 * chunks.len() as f32));
            let block_w = (max_row_w * size_vh / aspect).clamp(0.10, 0.80);
            let block_h = (chunks.len() as f32 * size_vh * 1.44).clamp(0.08, 0.44);

            // Pick a glass position that minimizes overlap with still-visible recent lines.
            let mut best_cx = 0.5_f32;
            let mut best_cy = 0.44_f32;
            let mut best_rect = [0.1, 0.2, 0.9, 0.5];
            let mut best_cost = f32::INFINITY;
            for cand in 0..7 {
                let (ax, ay) = if paired {
                    (
                        if lane == 2 { 0.275 } else { 0.725 },
                        [0.61, 0.48, 0.31, 0.66, 0.39, 0.25, 0.55][cand],
                    )
                } else if response {
                    [
                        (0.50, 0.62),
                        (0.31, 0.62),
                        (0.72, 0.36),
                        (0.31, 0.39),
                        (0.48, 0.52),
                        (0.68, 0.24),
                        (0.32, 0.28),
                    ][cand]
                } else {
                    anchor_bands[(li + cand) % anchor_bands.len()]
                };
                let jx = rng.range(-0.07, 0.07);
                let jy = rng.range(-0.045, 0.045);
                let (left, right) = match lane {
                    2 => (0.070, 0.480),
                    3 => (0.520, 0.930),
                    _ => (0.09, 0.91),
                };
                let min_cx = left + block_w * 0.5;
                let max_cx = right - block_w * 0.5;
                let cx = (ax + jx).clamp(min_cx, max_cx);
                let min_cy = (0.14 + block_h * 0.5).min(0.45);
                let max_cy = (caption_bottom - block_h * 0.5).max(0.46);
                let cy = (ay + jy).clamp(min_cy, max_cy);
                let rect = [
                    cx - block_w * 0.55,
                    cy - block_h * 0.58,
                    cx + block_w * 0.55,
                    cy + block_h * 0.58,
                ];
                let mut cost = (cand as f32) * 0.002;
                for prev in placed_lines.iter().rev().take(8) {
                    if prev.fog_at + 10. > line.start {
                        let live = prev.end > line.start;
                        let decay = 1. / (1. + (line.start - prev.end).max(0.) as f32);
                        let area = rect_overlap_area(rect, prev.rect);
                        if live && area > 0.00001 {
                            cost += 100. + area * 1000.;
                        } else {
                            cost += area * 20. * decay;
                        }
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
                if prev.end <= line.start
                    && prev.fog_at + 8. > line.start
                    && rect_overlap_area(best_rect, prev.rect) > 0.002
                    && prev.clear_by.is_none()
                {
                    // Retire only finished text. Do not accelerate the
                    // condensation of a voice that is still singing.
                    prev.fog_at = prev.fog_at.min((line.start - 1.05).max(prev.end));
                    prev.clear_by = Some((line.start + 0.06).max(prev.fog_at + 0.42));
                }
            }

            let line_tilt = rng.range(-0.045, 0.045);
            let mut placed_chars = Vec::new();
            let mut min_x = 1.0_f32;
            let mut min_y = 1.0_f32;
            let mut max_x = 0.0_f32;
            let mut max_y = 0.0_f32;

            for (ri, (row, &row_em)) in chunks.iter().zip(&row_em_widths).enumerate() {
                let row_vh = size_vh * if ri == 0 { 1.0 } else { 0.88 };
                let row_w = row_em * row_vh / aspect;
                let row_offset_x = if !paired && chunks.len() > 1 {
                    if ri == 0 { -0.025 } else { 0.035 }
                } else {
                    0.0
                };
                let start_x =
                    (best_cx + row_offset_x - row_w * 0.5).clamp(0.08, (0.92 - row_w).max(0.08));
                let row_y =
                    best_cy + (ri as f32 - (chunks.len() as f32 - 1.0) * 0.5) * (size_vh * 1.44);
                let mut cursor_x = start_x;
                let mut word_phase = 0.;
                for (ci, (&ch, &(cs, cd))) in chars[row.clone()]
                    .iter()
                    .zip(&timings[row.clone()])
                    .enumerate()
                {
                    let i = row.start + ci;
                    let strength = pressure[i];
                    let cell = &phrase.cells[i];
                    let adv = cell.width * row_vh * strength / aspect;
                    if timing_gap(ch) {
                        cursor_x += adv;
                        continue;
                    }
                    let links = [
                        i > row.start && cell.links_left,
                        i + 1 < row.end && phrase.cells[i + 1].links_left,
                    ];
                    let roman = cell.word.is_some();
                    if i == row.start || cell.word == Some(i) {
                        word_phase = rng.range(0., std::f32::consts::TAU);
                    }
                    // One baseline for a whole word, with a small hand drift.
                    // Independent vertical offsets destroy joined ascenders.
                    let wave = (word_phase + ci as f32 * 0.56).sin();
                    let variation = if roman {
                        1. + wave * 0.016
                    } else {
                        rng.range(0.94, 1.08)
                    };
                    let char_scale = row_vh * strength * variation;
                    let nx = cursor_x + adv * 0.5;
                    let ny = row_y - row_vh * (strength - 1.) * 0.28
                        + (nx - best_cx) * line_tilt * aspect.min(1.7)
                        + if roman {
                            wave * 0.019 * row_vh
                        } else {
                            rng.range(-0.074, 0.074) * row_vh.min(0.108)
                        };
                    let rot = line_tilt
                        + if roman {
                            wave * 0.018
                        } else {
                            rng.range(-0.075, 0.075)
                        };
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
                    let ink = if links[0] || links[1] {
                        cursive::glyph(ch)
                    } else if cell.text.len() == ch.len_utf8() {
                        glyph_ink(ch)
                    } else {
                        None
                    };
                    let silhouette = if ink.is_none() {
                        shapes.get(cell.text)
                    } else {
                        None
                    };
                    placed_chars.push(PlacedChar {
                        ink,
                        silhouette,
                        nx,
                        ny,
                        size_vh: char_scale,
                        rot,
                        start: cs,
                        write_dur: if links[1] && !mode.stamped() {
                            cd.min((phrase.cells[i + 1].at - cs).max(0.001))
                        } else {
                            cd
                        },
                        links,
                        seed,
                        drip,
                    });
                    cursor_x += adv * if roman { 1. } else { rng.range(0.975, 1.025) };
                }
            }

            if !placed_chars.is_empty()
                && placed_chars
                    .iter()
                    .all(|ch| ch.ink.is_some() || ch.silhouette.is_some())
            {
                placed_lines.push(PlacedLine {
                    start: line.start,
                    end: line.end,
                    clear_by: None,
                    fog_at,
                    chars: placed_chars,
                    rect: [min_x, min_y, max_x, max_y],
                });
            } else {
                missing.push(if response {
                    lyric_ink::Missing::Answer(li)
                } else {
                    lyric_ink::Missing::Lead(li)
                });
            }
        }

        let latest_fog = placed_lines
            .iter()
            .scan(f64::NEG_INFINITY, |latest, line| {
                *latest = latest.max(line.fog_at);
                Some(*latest)
            })
            .collect();
        Self {
            mode,
            lyrics_ptr: lyrics as *const LoadedLyrics as usize,
            line_count: lyrics.lines.len(),
            aspect_key: (aspect * 100.0).round() as u32,
            lines: placed_lines,
            missing: missing.into(),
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
        }
    }
}

// A slower syllable presses a little deeper into the film of condensation.
// Sample-space bounds protect thin Latin joins and the counters of dense Han.
fn nib_px(size_px: f32, stroke_count: usize, time: f64) -> f32 {
    let thin = (6.0 / stroke_count.max(1) as f32).sqrt().clamp(0.50, 1.);
    let pressure = 0.92 + 0.19 * smoothstep01((time - 0.04) / 0.47) as f32;
    let small = (size_px / 75.).clamp(0.84, 1.);
    (size_px * 0.078 * thin * small * pressure).clamp(1.72, 12.)
}

fn smoothstep01(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

// Integrate a short exponential exposure over the strokes themselves. No
// previous draw is needed, so pausing, seeking and changing refresh rates
// leave exactly the same pool of light under the same pen position.
#[derive(Default)]
struct Exposure {
    x: f32,
    y: f32,
    weight: f32,
}
impl Exposure {
    fn add(&mut self, xy: [f32; 2], local: f64, duration: f64) {
        let elapsed = local.clamp(0., duration);
        let age = local - elapsed;
        if age > 0.75 || elapsed <= 0. {
            return;
        }
        let weight = ((1. - (-elapsed / 0.115).exp()) * (-age / 0.115).exp()) as f32;
        self.x += xy[0] * weight;
        self.y += xy[1] * weight;
        self.weight += weight;
    }
    fn spotlight(self) -> [f32; 4] {
        if self.weight < 0.001 {
            return [0.5, 0.42, 0.17, 0.];
        }
        [
            self.x / self.weight,
            self.y / self.weight,
            0.17,
            self.weight.min(1.),
        ]
    }
}

impl NebbiaPainter {
    pub(crate) fn missing(&self) -> Arc<[lyric_ink::Missing]> {
        self.scene
            .as_ref()
            .map(|s| s.missing.clone())
            .unwrap_or_default()
    }
    /// Frees the CPU mask buffer and cached layout when leaving Nebbia mode.
    pub fn clear(&mut self) {
        self.scene = None;
        self.mask = Vec::new();
        self.drops = Vec::new();
        self.width = 0;
        self.height = 0;
        clear_paths();
    }

    /// Updates the wiped-fog R8 mask, dynamic stroke beads/drips, and writing spotlight
    /// for `(lyrics, time, fog_recovery)` at `(width, height)`.
    #[cfg(test)]
    pub fn render_frame(
        &mut self,
        lyrics: &LoadedLyrics,
        time: f64,
        fog_recovery: f32,
        width: u32,
        height: u32,
    ) -> (&[u8], &[NebbiaDrop], [f32; 4]) {
        let (mask, drops, tip, _, _) =
            self.render_mask(lyrics, time, fog_recovery, width, height, Reveal::Auto, 1.);
        (mask, drops, tip)
    }
    pub(crate) fn render_mask(
        &mut self,
        lyrics: &LoadedLyrics,
        time: f64,
        fog_recovery: f32,
        width: u32,
        height: u32,
        mode: Reveal,
        scale: f32,
    ) -> (
        &[u8],
        &[NebbiaDrop],
        [f32; 4],
        Arc<[lyric_ink::Missing]>,
        u64,
    ) {
        warm_strokes();
        let aspect = width as f32 / height.max(1) as f32;
        let epoch = strokes_epoch();
        if self
            .scene
            .as_ref()
            .is_none_or(|s| s.mode != mode || !s.matches(lyrics, aspect))
            || self.last_epoch != epoch
        {
            self.scene = Some(NebbiaScene::compose(lyrics, aspect, mode));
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
        if width == 0 || height == 0 {
            return (
                &self.mask,
                &self.drops,
                Exposure::default().spotlight(),
                self.missing(),
                epoch,
            );
        }

        let refog = f64::from(fog_recovery.clamp(3.0, 16.0));
        let w_f = width as f32;
        let h_f = height as f32;
        let mut halo = Exposure::default();

        if let Some(scene) = &self.scene {
            let end = scene
                .lines
                .partition_point(|line| line.start <= time + 0.05);
            let oldest = time - 2.8 - refog * 2.2;
            let start = scene.latest_fog[..end].partition_point(|&fog_at| fog_at <= oldest);
            for line in &scene.lines[start..end] {
                // Smooth condensation re-fogging after the line finishes.
                let recovery = line
                    .clear_by
                    .map_or(refog, |by| refog.min((by - line.fog_at).max(0.2)));
                let refog_t = ((time - line.fog_at) / recovery).clamp(0.0, 1.0);
                let clarity = (1.0 - smoothstep01(refog_t)) as f32;
                let bead_vis =
                    (1.0 - smoothstep01((time - line.fog_at - 2.8) / (refog * 2.2))) as f32;
                if clarity <= 0.008 && bead_vis <= 0.015 {
                    continue;
                }

                let center = (line.rect[0] + line.rect[2]) * 0.5;
                let size_factor = scale.sqrt();
                let mut previous_exit = None;
                for c in &line.chars {
                    if time < c.start {
                        continue;
                    }
                    let nx = center + (c.nx - center) * size_factor;
                    let ny = 0.14 + (c.ny - 0.14) * scale;
                    let size_px = c.size_vh * h_f * size_factor;
                    let stamped = mode.stamped();
                    let clarity = if stamped && mode != Reveal::Line {
                        clarity * smoothstep01((time - c.start) / 0.105) as f32
                    } else {
                        clarity
                    };
                    let Some(ink) = c.ink.as_ref() else {
                        if let Some(shape) = c.silhouette.as_ref() {
                            if !stamped {
                                halo.add([nx, ny], time - c.start, c.write_dur);
                            }
                            shape.paint(
                                &mut self.mask,
                                [width, height],
                                [nx * w_f, ny * h_f],
                                size_px,
                                c.rot,
                                if stamped {
                                    1.
                                } else {
                                    ((time - c.start) / c.write_dur) as f32
                                },
                                clarity,
                            );
                        }
                        continue;
                    };
                    let stroke_count = ink.strokes.len();
                    let mut local = time - c.start + if stamped { c.write_dur + 0.001 } else { 0. };

                    // Keep complex multi-stroke kanji legible by gently thinning their finger width.
                    let stroke_px = nib_px(size_px, stroke_count, c.write_dur);

                    let cx = nx * w_f;
                    let cy = ny * h_f;
                    let (sn, cs) = c.rot.sin_cos();
                    let to_px = |ex: f32, ey: f32| -> (f32, f32) {
                        let lx = (ex - 0.5) * size_px;
                        let ly = (ey - 0.5) * size_px;
                        (cx + lx * cs - ly * sn, cy + lx * sn + ly * cs)
                    };

                    // Construct joins only between compatible lowercase forms
                    // within this row. Timing belongs to the incoming letter,
                    // so a syllable never appears ahead of its actual cue.
                    let points = &ink.strokes[0].pts;
                    let contact = |i: usize| to_px(points[i].0, points[i].1);
                    let bridge = if c.links[0] {
                        previous_exit.take().and_then(|exit| {
                            cursive::Bridge::new(exit, [contact(0), contact(1)], size_px)
                        })
                    } else {
                        None
                    };
                    previous_exit =
                        c.links[1].then(|| [contact(points.len() - 2), contact(points.len() - 1)]);
                    let joining = bridge.is_some();
                    let mut writing = c.write_dur;
                    if let Some(bridge) = bridge {
                        let duration = (writing * 0.16).min(0.032);
                        let progress = (local / duration).clamp(0., 1.) as f32;
                        if clarity > 0.008 && progress > 0. {
                            paint_bridge(
                                &mut self.mask,
                                width,
                                height,
                                &bridge,
                                progress,
                                stroke_px,
                                clarity,
                            );
                        }
                        if !stamped && local < duration + 0.75 {
                            let (x, y) = bridge.at(progress);
                            halo.add([x / w_f, y / h_f], local, duration);
                        }
                        local -= duration;
                        writing -= duration;
                    }
                    let gap = 0.036_f64.min(writing * 0.20 / stroke_count.max(1) as f64);
                    let ink_time =
                        (writing - gap * stroke_count.saturating_sub(1) as f64).max(0.0001);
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
                                [joining && si == 0, c.links[1] && si == 0],
                                clarity,
                                &to_px,
                            );
                        }

                        if !stamped && local < dur + 0.75 {
                            let lag = 0.065_f64.min(local.min(dur) * 0.4);
                            let sample = ((local.min(dur) - lag) / dur).clamp(0., 1.);
                            let [tx, ty, _, _] = st.point_at(
                                (sample * 0.4 + smoothstep01(sample) * 0.6) as f32 * st.len,
                            );
                            let (x, y) = to_px(tx, ty);
                            halo.add([x / w_f, y / h_f], local, dur);
                        }

                        // Emit glistening stroke-edge water beads along larger characters.
                        if mode != Reveal::Line
                            && bead_vis > 0.08
                            && self.drops.len() < MAX_INK_DROPS
                            && size_px >= 28.0
                        {
                            let bead_s =
                                st.len * (0.28 + 0.56 * ((c.seed * 7.3 + si as f32 * 1.9).fract()));
                            if drawn >= bead_s && (c.seed * 17.1 + si as f32 * 0.39).fract() < 0.37
                            {
                                let [bx, by, nx, ny] = st.point_at(bead_s);
                                let side = if (si & 1) == 0 { 1.0 } else { -1.0 };
                                let off = (stroke_px * 0.48) / size_px.max(1.0);
                                let (px_x, px_y) =
                                    to_px(bx + nx * off * side, by + ny * off * side);
                                let r_vh = (0.0019 + 0.0017 * c.seed) * (0.55 + 0.45 * bead_vis);
                                self.drops.push(NebbiaDrop {
                                    shape: [px_x / w_f, px_y / h_f, r_vh, 1.06],
                                    trail: [0.0; 4],
                                });
                            }
                        }

                        // Emit a vertical gravity drip rolling down from finished strokes!
                        if let Some((drip_si, ref drip)) = c.drip
                            && mode != Reveal::Line
                            && si == (drip_si % stroke_count)
                            && p >= 1.0
                            && bead_vis > 0.05
                            && self.drops.len() < MAX_INK_DROPS
                        {
                            let after = local - dur;
                            if after > drip.delay {
                                let fall_t = (after - drip.delay) as f32;
                                let dist =
                                    (fall_t * drip.speed * (0.45 + 0.55 * (fall_t * 0.6).min(1.0)))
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

        let spotlight = halo.spotlight();
        (&self.mask, &self.drops, spotlight, self.missing(), epoch)
    }
}

fn paint_bridge(
    mask: &mut [u8],
    width: u32,
    height: u32,
    bridge: &cursive::Bridge,
    progress: f32,
    stroke_px: f32,
    clarity: f32,
) {
    // The hand relaxes at the apex and presses again into the next letter.
    let nib = |t: f32| (stroke_px * (0.44 + 0.18 * (2. * t - 1.).powi(2))).max(0.92);
    let mut prev = bridge.at(0.);
    let mut thickness = nib(0.);
    for step in 1..=6 {
        let t = (step as f32 / 6.).min(progress);
        let next = bridge.at(t);
        let tip = nib(t);
        raster_capsule_3layer(
            mask,
            width,
            height,
            prev.0,
            prev.1,
            next.0,
            next.1,
            [thickness, tip],
            clarity,
        );
        if t >= progress {
            break;
        }
        prev = next;
        thickness = tip;
    }
}

// Arc-length pressure belongs to the finished path. An already written part
// keeps its weight when the clock advances, pauses, or seeks backwards.
fn pen_width(base: f32, u: f32, direction_y: f32, links: [bool; 2]) -> f32 {
    let ease = |v: f32| {
        let v = v.clamp(0., 1.);
        v * v * (3. - 2. * v)
    };
    let entry = if links[0] { 0.62 } else { 0.50 };
    let exit = if links[1] { 0.62 } else { 0.39 };
    let load = 1.015 + 0.135 * direction_y.clamp(-1., 1.);
    let body = entry + (load - entry) * ease(u / 0.19);
    let pressure = exit + (body - exit) * ease((1. - u) / 0.26);
    (base * pressure).max(0.92)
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
    links: [bool; 2],
    clarity: f32,
    to_px: &impl Fn(f32, f32) -> (f32, f32),
) {
    let mut prev = to_px(stroke.pts[0].0, stroke.pts[0].1);
    // A dot is a single press, not an entire rise and fall squeezed into
    // two points. Keep punctuation and the dots of i and j legible.
    let width_at = |u: f32, dy: f32| {
        if stroke.len <= 0.11 {
            stroke_px * 0.91
        } else {
            pen_width(stroke_px, u, dy, links)
        }
    };
    let mut thickness = width_at(0., 0.);
    let inv_length = stroke.len.recip();
    for i in 1..stroke.pts.len() {
        let s0 = stroke.cum[i - 1];
        let s1 = stroke.cum[i];
        if s0 >= drawn {
            break;
        }
        let span = s1 - s0;
        if span < 1e-6 {
            continue;
        }
        let target = to_px(stroke.pts[i].0, stroke.pts[i].1);
        let origin = prev;
        let dy = (stroke.pts[i].1 - stroke.pts[i - 1].1) / span;
        // Long straight stems often contain only two points. Sample their
        // pressure curve as well, keeping short dot strokes compact.
        let steps = if span * inv_length > 0.22 && stroke.len > 0.11 {
            (span * inv_length * 6.).ceil() as usize
        } else {
            1
        };
        let visible = ((drawn - s0) / span).min(1.);
        for k in 1..=steps {
            let station = k as f32 / steps as f32;
            let t = station.min(visible);
            let next = (
                origin.0 + (target.0 - origin.0) * t,
                origin.1 + (target.1 - origin.1) * t,
            );
            let target_width = width_at((s0 + station * span) * inv_length, dy);
            let tip = if t < station {
                let portion = (1. - (station - t) * steps as f32).clamp(0., 1.);
                thickness + portion * (target_width - thickness)
            } else {
                target_width
            };
            raster_capsule_3layer(
                mask,
                width,
                height,
                prev.0,
                prev.1,
                next.0,
                next.1,
                [thickness, tip],
                clarity,
            );
            prev = next;
            thickness = tip;
            if t >= visible {
                break;
            }
        }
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
    stroke_px: [f32; 2],
    clarity: f32,
) {
    let start_w = stroke_px[0] * 0.5;
    let change = (stroke_px[1] - stroke_px[0]) * 0.5;
    let r_outer = stroke_px[0].max(stroke_px[1]) * 0.66 + 1.25;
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
            let w_mid = start_w + change * h;
            let w_outer = w_mid * 1.30;
            let w_core = w_mid * 0.62;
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
        let counts: Vec<_> = chars[2..]
            .iter()
            .map(|ch| ch.ink.as_ref().map_or(0, |ink| ink.strokes.len()))
            .collect();
        assert_eq!(counts, [5, 4, 6, 9, 6], "every hanzi needs its own strokes");
    }

    fn wait_for_strokes() {
        warm_strokes();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while strokes_epoch() == 0 {
            assert!(
                std::time::Instant::now() < deadline,
                "stroke loader timed out"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    #[test]
    fn pen_ignores_zero_width_separators_in_both_layout_and_timing() {
        wait_for_strokes();
        let lyrics = LoadedLyrics {
            word_timed: true,
            lines: vec![LoadedLine {
                start: 1.,
                end: 4.,
                text: "风\u{200b}起".into(),
                words: vec![(1., 1.35, "风".into()), (3., 4., "起".into())],
                ..Default::default()
            }],
        };
        let scene = NebbiaScene::build(&lyrics, 1.6);
        assert_eq!(scene.lines.len(), 1);
        assert_eq!(scene.lines[0].chars.len(), 2);
        assert_eq!(scene.lines[0].chars[1].start, 3.);
    }

    #[test]
    fn pen_keeps_known_strokes_around_real_script_fallbacks() {
        wait_for_strokes();
        for text in ["风안녕夜", "駅で café", "雨龘夜", "星e\u{301}河"] {
            let lyrics = LoadedLyrics {
                word_timed: true,
                lines: vec![LoadedLine {
                    start: 0.,
                    end: 4.,
                    text: text.into(),
                    ..Default::default()
                }],
            };
            let scene = NebbiaScene::build(&lyrics, 1.6);
            assert_eq!(scene.lines.len(), 1, "{text} must stay on the glass");
            assert!(
                scene.missing.is_empty(),
                "{text} must not trigger duplicate captions"
            );
            let mut painter = NebbiaPainter::default();
            let (mask, _, _) = painter.render_frame(&lyrics, 4.1, 8., 960, 540);
            for c in &scene.lines[0].chars {
                let x = (c.nx * 960.) as usize;
                let y = (c.ny * 540.) as usize;
                let r = (c.size_vh * 540. * 0.39) as usize;
                assert!(
                    (y.saturating_sub(r)..(y + r).min(540)).any(|j| mask
                        [j * 960 + x.saturating_sub(r)..j * 960 + (x + r).min(960)]
                        .iter()
                        .any(|&v| v > 12)),
                    "empty cell in {text}"
                );
            }
        }
    }

    #[test]
    fn pen_prefers_a_natural_phrase_boundary_over_an_orphan_initial() {
        let text: Vec<_> = "回声留在 Signal B 以北".chars().collect();
        let rows = split_line_chunks(&text);
        let words: Vec<_> = rows
            .iter()
            .map(|r| text[r.clone()].iter().collect::<String>())
            .collect();
        assert!(words.iter().any(|s| s.contains("Signal B")), "{words:?}");
    }

    #[test]
    fn pen_matching_does_not_lose_the_next_timed_word_over_a_comma() {
        let line = LoadedLine {
            start: 1.,
            end: 7.,
            text: "玻璃，微光".into(),
            words: vec![(1., 2., "玻璃".into()), (5.75, 7., "微光".into())],
            ..Default::default()
        };
        let timings = Phrase::new(&line).cells;
        assert_eq!(timings[3].at, 5.75);
        assert!(timings[2].at >= timings[1].at && timings[2].at < 5.75);
    }

    #[test]
    fn pen_background_has_an_independent_onset_and_can_outlast_the_lead() {
        wait_for_strokes();
        let lyrics = LoadedLyrics {
            word_timed: true,
            lines: vec![LoadedLine {
                start: 1.,
                end: 3.,
                text: "雨".into(),
                background_vocals: vec![folia_core::BackgroundVocal {
                    start: 2.,
                    end: 4.,
                    text: "回声".into(),
                    agent_id: Some("v2".into()),
                    ..Default::default()
                }],
                ..Default::default()
            }],
        };
        let scene = NebbiaScene::build(&lyrics, 1.6);
        assert_eq!(scene.lines.len(), 2);
        assert_eq!(scene.lines[1].chars[0].start, 2.);
        assert!(scene.lines[1].fog_at >= 4.);
        assert_eq!(
            rect_overlap_area(scene.lines[0].rect, scene.lines[1].rect),
            0.
        );
    }

    #[test]
    fn pen_glass_uses_the_same_phrase_schedule_without_reflow() {
        use lyric_ink::Reveal;
        wait_for_strokes();
        let song = LoadedLyrics {
            word_timed: true,
            lines: vec![LoadedLine {
                start: 1.,
                end: 6.,
                text: "回声 Echo".into(),
                words: vec![(1., 2., "回声".into()), (3., 5., "Echo".into())],
                ..Default::default()
            }],
        };
        let glass = |mode| NebbiaScene::compose(&song, 1.6, mode);
        let original = glass(Reveal::Stroke);
        for mode in [Reveal::Auto, Reveal::Character, Reveal::Word, Reveal::Line] {
            let result = glass(mode);
            let chars = &result.lines[0].chars;
            assert_eq!(chars.len(), 6);
            for (g, ref_g) in chars.iter().zip(&original.lines[0].chars) {
                assert_eq!((g.nx, g.ny, g.size_vh), (ref_g.nx, ref_g.ny, ref_g.size_vh));
            }
            match mode {
                Reveal::Word => assert_eq!(
                    chars.iter().map(|g| g.start).collect::<Vec<_>>(),
                    [1., 1., 3., 3., 3., 3.]
                ),
                Reveal::Line => assert!(chars.iter().all(|g| g.start == 1.)),
                _ => assert!(chars.windows(2).all(|p| p[0].start < p[1].start)),
            }
        }
    }

    #[test]
    fn pen_light_touch_stays_visible_and_a_sustained_note_takes_more_pressure() {
        let small = nib_px(32., 2, 0.08);
        assert!(small >= 1.9 && small < 2.6, "{small}px");
        let syllable = nib_px(64., 6, 0.12);
        let held = nib_px(64., 6, 0.68);
        assert!(held > syllable * 1.08 && held < syllable * 1.4);
        assert!(nib_px(64., 14, 0.68) < held);
        assert!(nib_px(46., 12, 0.55) < nib_px(46., 3, 0.55));
    }

    #[test]
    fn pen_light_follows_the_same_head_after_a_direct_seek() {
        wait_for_strokes();
        let song = LoadedLyrics {
            word_timed: false,
            lines: vec![LoadedLine {
                start: 1.,
                end: 6.,
                text: "写在雨夜".into(),
                ..Default::default()
            }],
        };
        let mut painter = NebbiaPainter::default();
        for tick in 10..33 {
            painter.render_frame(&song, tick as f64 / 10., 6., 640, 360);
        }
        let sequential = painter.render_frame(&song, 3.36, 6., 640, 360).2;
        painter.clear();
        let after_seek = painter.render_frame(&song, 3.36, 6., 640, 360).2;
        assert_eq!(after_seek, sequential, "lighting depends on frame count");
    }

    #[test]
    fn corrupt_override_uses_the_packaged_table() {
        let path = std::env::current_exe().unwrap();
        let index = load_strokes(Some(&path)).unwrap();
        assert!(index.contains_key(&'收'));
        assert!(
            index_nbst(
                [
                    b"NBST".as_slice(),
                    &1u32.to_le_bytes(),
                    &u32::MAX.to_le_bytes()
                ]
                .concat()
            )
            .is_err()
        );
    }

    #[test]
    fn unknown_characters_never_receive_invented_strokes() {
        wait_for_strokes();
        assert!(glyph_ink('\u{10fffd}').is_none());
        let lyrics = LoadedLyrics {
            word_timed: false,
            lines: vec![
                LoadedLine {
                    start: 0.,
                    end: 1.,
                    text: "FM\u{10fffd}星".into(),
                    ..Default::default()
                },
                LoadedLine {
                    start: 1.,
                    end: 3.,
                    text: "星".into(),
                    ..Default::default()
                },
            ],
        };
        let scene = NebbiaScene::build(&lyrics, 1.6);
        assert_eq!(
            scene.lines.len(),
            1,
            "a partial word must never remain behind the fallback"
        );
        assert_eq!(scene.lines[0].start, 1.);
    }

    #[test]
    fn wrapped_handwriting_keeps_word_timestamps_and_punctuation() {
        wait_for_strokes();
        let line = LoadedLine {
            start: 1.0,
            end: 10.0,
            text: "星河落进玻璃窗，雨夜仍然会唱歌".into(),
            words: vec![
                (1.0, 2.0, "星河落进玻璃窗，".into()),
                (8.0, 10.0, "雨夜仍然会唱歌".into()),
            ],
            ..Default::default()
        };
        let lyrics = LoadedLyrics {
            word_timed: true,
            lines: vec![line],
        };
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
            let mut map =
                read_strokes(BUNDLED_STROKES).expect("AnimCJK NBST should decode cleanly");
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

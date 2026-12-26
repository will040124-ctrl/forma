//! Wall and architectural shots share a native inscription mask. The score
//! follows the transport while lyrics have their own TTML/LRC time and offset.
use crate::lyric_ink::{self, Phrase, Responses, Reveal, strokes};
use crate::lyrics_page::{LoadedLine, LoadedLyrics};
use forma_scene::{Block, Frame, Quality, Theme};
use gpui::{
    AnyElement, Bounds, DirectXSurface, IntoElement, PaintSurface, Pixels, ScaledPixels, canvas,
    prelude::*,
};
use std::{
    cell::RefCell,
    collections::HashSet,
    ffi::c_void,
    fmt,
    ptr::NonNull,
    rc::Rc,
    sync::{Arc, Weak},
};
use windows::{
    Win32::Graphics::Direct3D11::{ID3D11Device, ID3D11DeviceContext},
    core::Interface,
};

const WALL: &[u8] = include_bytes!("../../../../tools/forma-scenes/themes/wall.json");

// Must match the native Row. Only independent cells go to the pen. Keep
// contextual shaping (including combining sequences) in DirectWrite.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
#[repr(u32)]
enum Script {
    Pen = 0,
    English = 1,
    Shaped = 2,
}

impl Script {
    fn of(text: &str) -> Self {
        if text.chars().any(lyric_ink::is_latin) && !text.chars().any(lyric_ink::is_east_asian) {
            return Self::English;
        }
        if text.chars().all(|c| {
            c.is_whitespace()
                || lyric_ink::is_latin(c)
                || lyric_ink::is_east_asian(c)
                || matches!(c, '\u{0300}'..='\u{036f}')
                || c.is_ascii_graphic()
                || matches!(c, '\u{b7}' | '\u{200b}' | '\u{2010}'..='\u{2027}' | '\u{2060}'
                    | '\u{2030}'..='\u{205e}' | '\u{2100}'..='\u{27bf}' | '\u{2e80}'..='\u{303f}'
                    | '\u{3041}'..='\u{3096}' | '\u{30a0}'..='\u{30ff}' | '\u{3100}'..='\u{312f}'
                    | '\u{3400}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{feff}'
                    | '\u{ff01}'..='\u{ff60}' | '\u{20000}'..='\u{323af}')
        }) {
            Self::Pen
        } else {
            Self::Shaped
        }
    }
}

// A UTF-16 range is one physical mark. A Latin word is shaped in one
// DirectWrite call, while Han and kana retain their individual pen paths.
#[repr(C)]
#[derive(Debug)]
struct Mark {
    offset: u32,
    units: u32,
    roman: u32,
    left: f32,
    width: f32,
    duration: f32,
    pressure: f32,
}

#[repr(C)]
struct Row {
    text: *const u16,
    stamps: *const f32,
    script: Script,
    len: u32,
    index: u32,
    start: f32,
    end: f32,
    release: f32,
    marks: *const Mark,
    count: u32,
    split: u32,
    voice: u32,
    stamped: u32,
    anchor: f32,
    accent: f32,
}

const _: () = assert!(size_of::<Mark>() == 28 && size_of::<Block>() == 32);
const _: () = assert!(size_of::<Frame>() == 336);
const _: () = assert!(size_of::<Row>() == 48 + 3 * size_of::<usize>());

unsafe extern "C" {
    fn forma_station_open(device: *mut c_void, json: *const u8, len: usize) -> *mut c_void;
    fn forma_station_close(native: *mut c_void);
    fn forma_station_contour(
        native: *mut c_void,
        utf16: *const u16,
        units: u32,
        curves: *const lyric_ink::shapes::Curve,
        count: u32,
    ) -> bool;
    fn forma_station_glyph(native: *mut c_void, ch: u16, xy: *const [f32; 2], count: u32) -> bool;
    fn forma_station_draw(
        native: *mut c_void,
        ctx: *mut c_void,
        camera: *const [[f32; 4]; 3],
        size: *const [u32; 4],
        score: *const Frame,
        boxes: *const Block,
        count: u32,
        lyric_time: f32,
        rows: *const Row,
        len: u32,
        reveal: bool,
        revision: u64,
    ) -> bool;
}

struct Line {
    marks: Vec<Mark>,
    split: u32,
    voice: u32,
    stamped: bool,
    anchor: f32,
    accent: f32,
    text: Vec<u16>,
    stamps: Vec<f32>,
    script: Script,
    index: usize,
    start: f32,
    end: f32,
    release: f32,
}

impl Line {
    #[cfg(test)]
    fn new(index: usize, line: &LoadedLine, next: Option<&LoadedLine>, duration: f64) -> Self {
        Self::compose(index, line, next, duration, Reveal::Auto)
    }
    fn compose(
        index: usize,
        line: &LoadedLine,
        next: Option<&LoadedLine>,
        duration: f64,
        mode: Reveal,
    ) -> Self {
        let mut script = Script::of(&line.text);
        if script == Script::English && mode == Reveal::Stroke {
            script = Script::Pen;
        }
        let phrase = Phrase::for_mode(line, mode);
        let cells = &phrase.cells;
        let split_cell = phrase.wrap(2).get(1).map(|row| row.start);
        let latin = line.text.chars().any(lyric_ink::is_latin);
        let text: Vec<u16> = line
            .text
            .chars()
            .flat_map(|ch| {
                let c = match ch {
                    '\u{3000}' => ch,
                    '\u{feff}' | '\u{2060}' if script == Script::Pen => '\u{200b}',
                    c if script == Script::Pen && c.is_whitespace() => ' ',
                    _ => ch,
                };
                let mut buf = [0; 2];
                c.encode_utf16(&mut buf);
                buf.into_iter().take(c.len_utf16())
            })
            .collect();
        let start = line.start as f32;
        let end = (line.end as f32).max(start + 0.05);
        let mut marks = Vec::with_capacity(cells.len());
        let mut stamps = vec![start; text.len()];
        let (mut i, mut split, mut cursor, mut gap) = (0, 0, 0f32, 0f32);
        let mut last = start;
        while i < cells.len() {
            let c = &cells[i];
            let blank = lyric_ink::timing_gap(c.ch);
            let roman = latin && c.word.is_some() && mode != Reveal::Stroke;
            let j = if roman { phrase.word_end(i) } else { i + 1 };
            let stop = cells.get(j).map_or(text.len(), |g| g.utf16);
            if !blank {
                last = (c.at as f32).clamp(last, end);
            }
            // Keep the complete Latin word as one shaped layout. Reveal the
            // original UTF-16 clusters within it without changing the kerning.
            if roman && mode == Reveal::Character {
                for cell in &cells[i..j] {
                    last = (cell.at as f32).clamp(last, end);
                    stamps[cell.utf16..cell.utf16 + cell.text.encode_utf16().count()].fill(last);
                }
            } else {
                stamps[c.utf16..stop].fill(last);
            }
            if blank {
                if !marks.is_empty() {
                    gap = (gap + c.width).min(1.);
                }
                i = j;
                continue;
            }
            if Some(i) == split_cell {
                split = marks.len() as u32;
            }
            let width = if roman {
                (cells[i..j].iter().map(|g| g.width).sum::<f32>() * 0.83).max(0.7)
            } else if lyric_ink::is_east_asian(c.ch) {
                1.
            } else {
                c.width.max(0.6)
            };
            cursor += gap;
            gap = 0.;
            marks.push(Mark {
                offset: c.utf16 as u32,
                units: (stop - c.utf16) as u32,
                roman: roman as u32,
                left: cursor,
                width,
                // The source cue determines the settled cut. Switching the
                // reveal timing must not re-engrave an already visible line.
                pressure: {
                    let hold = cells[i..j].iter().map(|c| c.duration as f32).sum::<f32>();
                    let attack = ((hold - 0.06) / 0.48).clamp(0., 1.);
                    0.88 + 0.24 * attack * attack * (3. - 2. * attack)
                },
                duration: if mode.stamped() {
                    0.105
                } else if roman {
                    0.205
                } else {
                    (c.duration as f32 * 0.86).clamp(0.06, 0.53)
                },
            });
            cursor += width;
            i = j;
        }
        for j in 0..marks.len() {
            if let Some(next) = marks.get(j + 1) {
                let span = stamps[next.offset as usize] - stamps[marks[j].offset as usize];
                marks[j].duration = marks[j].duration.min((span * 0.91).max(0.055));
            } else {
                marks[j].duration = marks[j].duration.min(0.244);
            }
        }
        let limit = next.map_or(
            if duration > 0. {
                duration as f32 - 0.12
            } else {
                end + 3.1
            },
            |n| n.start as f32 - 0.035,
        );
        let release = if limit > start {
            (end + 3.1).min(limit)
        } else {
            end + 3.1
        };
        Self {
            marks,
            split,
            voice: 0,
            stamped: mode.stamped(),
            anchor: 0.,
            accent: if line.is_chorus { 1.08 } else { 1. },
            text,
            script,
            stamps,
            index,
            start,
            end,
            release,
        }
    }
    fn row(&self) -> Row {
        Row {
            text: self.text.as_ptr(),
            stamps: self.stamps.as_ptr(),
            script: self.script,
            len: self.text.len() as u32,
            index: self.index as u32,
            start: self.start,
            end: self.end,
            release: self.release,
            marks: self.marks.as_ptr(),
            count: self.marks.len() as u32,
            split: self.split,
            voice: self.voice,
            stamped: self.stamped as u32,
            anchor: self.anchor,
            accent: self.accent,
        }
    }
}

#[cfg(test)]
fn light_time(position: f64, duration: f64, reduced: bool) -> f32 {
    crate::scene_engine::wall()
        .sample(position, duration, reduced)
        .from
        .kind[3]
}

struct Native {
    handle: NonNull<c_void>,
    device: ID3D11Device,
    integrated: bool,
    constrained: bool,
    waiting: u8,
    prepared: Option<(u64, u64)>,
    glyphs: HashSet<smallvec::SmallVec<[u16; 2]>>,
}
impl Drop for Native {
    fn drop(&mut self) {
        // SAFETY: one owner, destroyed on the same UI thread as creation.
        unsafe { forma_station_close(self.handle.as_ptr()) }
    }
}

#[derive(Default)]
struct State {
    native: Option<Native>,
    failed: bool,
    presented: bool,
    lines: Vec<Line>,
    lyrics: Option<Weak<LoadedLyrics>>,
    verses: Vec<usize>,
    anchors: Vec<f32>,
    active: Option<usize>,
    replies: Responses,
    voices: smallvec::SmallVec<[usize; 2]>,
    duration: f64,
    reduced: bool,
    scene: Option<Arc<Theme>>,
    quality: Quality,
    score: Frame,
    performed: Option<Frame>,
    revision: u64,
    #[cfg(test)]
    light: f32,
    at: f32,
    mode: Reveal,
    scale: f32,
    reveal: bool,
}

#[derive(Default)]
pub(crate) struct Layer(Rc<RefCell<State>>);

impl Layer {
    pub(crate) fn set_scene(
        &self,
        theme: Option<Arc<Theme>>,
        quality: Quality,
        performed: Option<Frame>,
    ) {
        let mut st = self.0.borrow_mut();
        st.performed = performed;
        let theme = theme.filter(|t| !t.surface().glass());
        let same = match (&st.scene, &theme) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if !same || st.quality != quality {
            st.scene = theme;
            st.quality = quality;
            st.failed = false;
            st.presented = false;
            if let Some(native) = &mut st.native {
                native.constrained = false;
            }
        }
    }

    pub fn clear(&self) {
        *self.0.borrow_mut() = State::default();
    }
    // The native pass runs after GPUI lays out captions. Reserve the line
    // as soon as it is submitted, including the first frame after a switch.
    pub fn owns_lyrics(&self) -> bool {
        let state = self.0.borrow();
        !state.failed && state.lyrics.as_ref().is_some_and(|w| w.strong_count() > 0)
    }

    #[cfg(test)]
    pub fn ready(&self) -> bool {
        let state = self.0.borrow();
        !state.failed && state.presented
    }
    #[cfg(test)]
    fn submit(
        &self,
        lyrics: Option<&Arc<LoadedLyrics>>,
        position: f64,
        duration: f64,
        time: f64,
        reveal: impl Into<Reveal>,
        reduced: bool,
    ) {
        self.submit_scaled(lyrics, position, duration, time, reveal.into(), reduced, 1.);
    }
    pub fn submit_scaled(
        &self,
        lyrics: Option<&Arc<LoadedLyrics>>,
        position: f64,
        duration: f64,
        time: f64,
        reveal: Reveal,
        reduced: bool,
        scale: f32,
    ) {
        let mut st = self.0.borrow_mut();
        st.scale = scale;
        st.score = st.performed.unwrap_or_else(|| {
            st.scene
                .as_deref()
                .unwrap_or_else(|| crate::scene_engine::wall())
                .sample(position, duration, reduced)
        });
        #[cfg(test)]
        {
            st.light = st.score.from.kind[3];
        }
        st.at = time as f32;
        let mode = if reduced { Reveal::Line } else { reveal };
        st.reveal = mode != Reveal::Line;
        let same = lyrics.map(Arc::as_ptr) == st.lyrics.as_ref().map(Weak::as_ptr);
        if !same {
            st.lyrics = lyrics.map(Arc::downgrade);
            st.verses.clear();
            st.anchors.clear();
            st.replies = lyrics.map(|l| Responses::new(l)).unwrap_or_default();
            if let Some(song) = lyrics {
                // Automatic interludes do not occupy a row. They must never shift the
                // authored verse indices, especially on the return from an instrumental.
                st.verses
                    .extend(song.lines.iter().enumerate().filter_map(|(i, line)| {
                        (!line.text.trim().is_empty() && line.text != folia_core::INTERLUDE_TEXT)
                            .then_some(i)
                    }));
                // A singer keeps the same horizontal bias across successive
                // verses. Vertical alternation still reserves the outgoing line.
                // Never invent a second singer from alternating LRC lines.
                let mut ids = st
                    .verses
                    .iter()
                    .filter_map(|&i| song.lines[i].agent_id.as_deref())
                    .filter(|id| !id.trim().is_empty());
                if let Some(first) = ids.next()
                    && let Some(second) = ids.find(|&id| id != first)
                {
                    st.anchors = st
                        .verses
                        .iter()
                        .map(|&i| match song.lines[i].agent_id.as_deref() {
                            Some(id) if id == first => -1.,
                            Some(id) if id == second => 1.,
                            _ => 0.,
                        })
                        .collect();
                }
                strokes::warm_strokes();
                if st.native.as_ref().is_some_and(|n| n.glyphs.len() > 512) {
                    st.native = None;
                    st.presented = false;
                }
            }
        }
        let active = lyrics.and_then(|song| {
            st.verses
                .partition_point(|&i| song.lines[i].start <= time)
                .checked_sub(1)
        });
        let tail = if reduced { 0. } else { Responses::TAIL };
        let voices = st.replies.visible(time, tail);
        if mode == st.mode
            && active == st.active
            && voices == st.voices
            && same
            && st.duration == duration
            && st.reduced == reduced
        {
            return;
        }
        st.mode = mode;
        st.revision = st.revision.wrapping_add(1);
        st.reduced = reduced;
        st.active = active;
        st.duration = duration;
        st.lines.clear();
        if let (Some(l), Some(i)) = (lyrics, active) {
            for j in i.saturating_sub(1)..=i {
                if reduced && j != i {
                    continue;
                }
                let row = &l.lines[st.verses[j]];
                let next = st.verses.get(j + 2).map(|&k| &l.lines[k]);
                let mut composed = Line::compose(j, row, next, duration, mode);
                composed.anchor = st.anchors.get(j).copied().unwrap_or(0.);
                st.lines.push(composed);
            }
        }
        // Stable lanes reserve the foot of the wall for answers and harmonies.
        for &index in &voices {
            let source = &st.replies.lines[index];
            let mut response = Line::compose(index, source, None, duration, mode);
            response.release = (source.end + tail) as f32;
            response.voice = st.replies.lane(index);
            st.lines.push(response);
        }
        st.voices = voices;
    }
    pub fn layer(&self, radius: Pixels) -> AnyElement {
        let state = self.0.clone();
        canvas(
            |_, _, _| (),
            move |area, _, win, _| {
                forma_ui::paint_squircle_fill(
                    win,
                    area,
                    f32::from(radius),
                    forma_ui::CONTINUOUS_RECT_SMOOTHNESS,
                    gpui::rgb(0x221d20),
                );
                let st = state.borrow();
                if st.failed {
                    return;
                }
                // The stroke table loads asynchronously. Let a paused first
                // frame refresh once the real paths replace the fallback.
                let epoch = strokes::strokes_epoch();
                let loading = epoch == 0 && st.native.as_ref().is_some_and(|n| n.waiting < 120);
                if !st.presented
                    || (st.lines.iter().any(|line| line.script == Script::Pen)
                        && (loading
                            || st.native.as_ref().and_then(|n| n.prepared)
                                != Some((st.revision, epoch))))
                {
                    win.request_animation_frame();
                }
                drop(st);
                let corner = f32::from(radius) * win.scale_factor();
                win.paint_directx_surface(area, Rc::new(Pass { state, corner }));
            },
        )
        .size_full()
        .into_any_element()
    }
}

struct Pass {
    state: Rc<RefCell<State>>,
    corner: f32,
}
impl fmt::Debug for Pass {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Forma scene")
    }
}
fn rect(b: Bounds<ScaledPixels>) -> [f32; 4] {
    [b.origin.x.0, b.origin.y.0, b.size.width.0, b.size.height.0]
}

impl DirectXSurface for Pass {
    fn draw(
        &self,
        device: &ID3D11Device,
        ctx: &ID3D11DeviceContext,
        _viewport: [u32; 2],
        surface: &PaintSurface,
    ) {
        let bounds = rect(surface.bounds);
        if bounds[2] < 1. || bounds[3] < 1. || surface.opacity < 0.001 {
            return;
        }
        let mut state = self.state.borrow_mut();
        if state.failed {
            return;
        }
        if state.native.as_ref().is_none_or(|n| n.device != *device) {
            // SAFETY: the pass owns a COM reference, JSON has static lifetime.
            let ptr = unsafe { forma_station_open(device.as_raw(), WALL.as_ptr(), WALL.len()) };
            let Some(handle) = NonNull::new(ptr) else {
                state.failed = true;
                return;
            };
            state.native = Some(Native {
                handle,
                device: device.clone(),
                integrated: forma_gpu::night::prefer_economy(device),
                constrained: false,
                waiting: 0,
                prepared: None,
                glyphs: HashSet::new(),
            });
        }
        let camera = [
            bounds,
            rect(surface.content_mask.bounds),
            [
                surface.opacity,
                self.corner,
                state.score.mix[3],
                state.scale,
            ],
        ];
        let State {
            native,
            lines,
            at,
            scene,
            quality,
            score,
            revision,
            reveal,
            ..
        } = &mut *state;
        let native = native.as_mut().unwrap();
        let mut rows = smallvec::SmallVec::<[Row; 2]>::new();
        let epoch = strokes::strokes_epoch();
        if epoch == 0 && !lines.is_empty() {
            native.waiting = native.waiting.saturating_add(1);
        }
        let prepare = native.prepared != Some((*revision, epoch));
        for line in lines.iter() {
            if prepare && line.script == Script::Pen {
                for mark in &line.marks {
                    let offset = mark.offset as usize;
                    let cluster = &line.text[offset..offset + mark.units as usize];
                    if mark.roman != 0 || native.glyphs.contains(cluster) {
                        continue;
                    }
                    let ch = cluster[0];
                    let median = (cluster.len() == 1)
                        .then(|| char::from_u32(u32::from(ch)))
                        .flatten()
                        .and_then(strokes::glyph_ink);
                    let cached = if let Some(g) = median {
                        let mut xy = Vec::new();
                        for path in &g.strokes {
                            xy.extend(path.pts.iter().map(|&(x, y)| [x, y]));
                            xy.push([f32::NAN, 0.]);
                        }
                        // SAFETY: the native cache copies these vertices synchronously.
                        unsafe {
                            forma_station_glyph(
                                native.handle.as_ptr(),
                                ch,
                                xy.as_ptr(),
                                xy.len() as u32,
                            )
                        }
                    } else if epoch != 0 || cluster.len() > 1 {
                        // Only try a shaped outline once the pen table is ready.
                        // An unsupported cluster falls through to DirectWrite.
                        let text = String::from_utf16_lossy(cluster);
                        if let Some(path) = lyric_ink::shapes::outline(&text) {
                            // SAFETY: both slices live for the synchronous geometry import.
                            unsafe {
                                forma_station_contour(
                                    native.handle.as_ptr(),
                                    cluster.as_ptr(),
                                    mark.units,
                                    path.as_ptr(),
                                    path.len() as u32,
                                )
                            }
                        } else {
                            true
                        }
                    } else {
                        false
                    };
                    if cached {
                        *revision = revision.wrapping_add(1);
                        native
                            .glyphs
                            .insert(smallvec::SmallVec::from_slice(cluster));
                    }
                }
            }
            if line.start <= *at && *at < line.release {
                rows.push(line.row());
            }
        }
        native.prepared = Some((*revision, epoch));
        let blocks = scene
            .as_deref()
            .unwrap_or_else(|| crate::scene_engine::wall())
            .blocks();
        let pixels = [bounds[2].round() as u32, bounds[3].round() as u32];
        let render = |budget: forma_scene::Budget| {
            let [w, h] = budget.output;
            let [mw, mh] = budget.material;
            // SAFETY: the context is borrowed from GPUI for this call only.
            // Rows borrow the active Lines and blocks borrow the immutable
            // Theme. Native code copies constants and geometry synchronously.
            unsafe {
                forma_station_draw(
                    native.handle.as_ptr(),
                    ctx.as_raw(),
                    &camera,
                    &[w, h, mw, mh],
                    &score.with_budget(budget),
                    blocks.as_ptr(),
                    blocks.len() as u32,
                    *at,
                    rows.as_ptr(),
                    rows.len() as u32,
                    *reveal,
                    *revision,
                )
            }
        };
        // A driver can reject a large surface even on a discrete adapter.
        // Retry in the same presentation and remember the smaller budget.
        let compact = Quality::Eco.budget(forma_scene::fit(pixels, 1536, 1280 * 900), true);
        let requested = if native.constrained {
            compact
        } else {
            quality.budget(pixels, native.integrated)
        };
        let mut success = render(requested);
        if !success && requested != compact {
            success = render(compact);
            native.constrained = true;
        }
        state.presented = success;
        state.failed = !success;
        if !success {
            state.native = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn light_clock_runs_once_for_the_whole_track() {
        assert_eq!(light_time(15.6, 40., false), 15.6);
        assert_eq!(light_time(90., 180., false), 20.);
        assert_eq!(light_time(241., 240., false), 40.);
        assert_eq!(light_time(0., 0., false), 0.);
        assert_eq!(light_time(3., 40., true), light_time(34., 40., true));
    }

    #[test]
    fn stroke_stamps_keep_spaces_and_surrogates() {
        let line = LoadedLine {
            text: "日 🌓".to_string(),
            start: 1.,
            end: 4.,
            words: vec![(1., 2., "日".into()), (2.5, 4., "🌓".into())],
            ..Default::default()
        };
        let item = Line::new(3, &line, None, 40.);
        assert_eq!(item.stamps, [1., 1., 2.5, 2.5]);
        assert_eq!(item.row().len as usize, item.stamps.len());
    }

    #[test]
    fn both_wall_courses_keep_spaced_verses_in_the_pen() {
        for gap in [" ", "\u{a0}", "\t", "\u{3000}", "  "] {
            let line = LoadedLine {
                text: format!("风{gap}起"),
                start: 1.,
                end: 4.,
                words: vec![(1., 1.8, "风".into()), (2.5, 4., "起".into())],
                ..Default::default()
            };
            for index in [0, 1] {
                let item = Line::new(index, &line, None, 40.);
                assert_eq!(item.row().script, Script::Pen);
                assert_eq!(item.text.len(), item.stamps.len());
                assert_eq!(item.text[1], if gap == "\u{3000}" { 0x3000 } else { 32 });
                assert_eq!(item.stamps[0], 1.);
                assert_eq!(*item.stamps.last().unwrap(), 2.5);
            }
        }
    }

    #[test]
    fn invisible_separators_do_not_consume_a_written_beat() {
        for words in ["夜风", "夜\u{200b}风"] {
            let line = LoadedLine {
                text: "夜\u{200b}风".into(),
                start: 1.,
                end: 4.,
                words: vec![(1., 3., words.into())],
                ..Default::default()
            };
            let item = Line::new(0, &line, None, 40.);
            assert_eq!(item.stamps, [1., 1., 2.]);
        }
    }

    #[test]
    fn rare_ideographs_and_long_verses_do_not_force_whole_line_shaping() {
        let verse = "雨后的车站，最后一班列车已经越过了遥远的群山。";
        assert!(verse.chars().count() > 20);
        for text in [verse, "风声 龘 依旧", "山𠀀河", "♪ 晚风 ☆", "风\u{200b}起"] {
            assert_eq!(Script::of(text), Script::Pen);
        }
        assert_eq!(Script::of("夜 after dark"), Script::Pen);
        assert_eq!(Script::of("مساء"), Script::Shaped);
        assert_eq!(Script::of("夜👨‍👩‍👦"), Script::Shaped);
    }

    #[test]
    fn english_words_arrive_together_with_their_punctuation() {
        let line = LoadedLine {
            text: "Don't turn—back.".into(),
            start: 1.,
            end: 6.,
            words: vec![
                (1., 2., "Don't".into()),
                (2.5, 4., "turn—".into()),
                (4., 6., "back.".into()),
            ],
            ..Default::default()
        };
        let item = Line::new(0, &line, None, 40.);
        assert_eq!(
            item.stamps,
            [[1.; 6].as_slice(), &[2.5; 5], &[4.; 5]].concat()
        );
    }

    #[test]
    fn untimed_english_preserves_compounds_and_mixed_scripts() {
        let line = LoadedLine {
            text: "灯灭 déjà-vu we’re here".into(),
            start: 1.,
            end: 6.,
            ..Default::default()
        };
        let item = Line::new(0, &line, None, 40.);
        assert!(item.stamps[0] < item.stamps[1]);
        assert!(item.stamps[3..10].iter().all(|&t| t == item.stamps[3]));
        assert!(item.stamps[11..16].iter().all(|&t| t == item.stamps[11]));
        assert!(item.stamps[11] < item.stamps[17]);
        assert_eq!(item.stamps.len(), line.text.encode_utf16().count());
    }

    #[test]
    fn native_ink_owns_the_first_frame_until_it_fails_or_clears() {
        let layer = Layer::default();
        assert!(!layer.owns_lyrics());
        let lyrics = Arc::new(LoadedLyrics {
            word_timed: false,
            lines: vec![],
        });
        layer.submit(Some(&lyrics), 0., 30., 0., true, false);
        assert!(layer.owns_lyrics());
        assert!(!layer.ready());
        layer.0.borrow_mut().failed = true;
        assert!(!layer.owns_lyrics());
        layer.clear();
        assert!(!layer.owns_lyrics());
    }

    #[test]
    fn pen_mixed_line_keeps_the_chinese_pen_and_english_word_time() {
        let data = LoadedLine {
            start: 1.,
            end: 6.,
            text: "雾 Signal B 以北".into(),
            words: vec![
                (1., 1.6, "雾".into()),
                (2.5, 3.5, "Signal".into()),
                (3.5, 4., "B".into()),
                (4.25, 6., "以北".into()),
            ],
            ..Default::default()
        };
        let line = Line::new(1, &data, None, 40.);
        assert_ne!(
            line.script,
            Script::English,
            "do not send Han through the Latin layout"
        );
        assert!(line.stamps[2..8].iter().all(|t| *t == 2.5));
        assert_eq!(line.stamps[11], 4.25);
        assert!(line.stamps[12] > 4.25);
    }

    #[test]
    fn pen_secondary_voice_survives_seek_across_the_lead_boundary() {
        let view = Layer::default();
        let song = Arc::new(LoadedLyrics {
            word_timed: true,
            lines: vec![
                LoadedLine {
                    start: 1.,
                    end: 3.,
                    text: "山".into(),
                    background_vocals: vec![folia_core::BackgroundVocal {
                        start: 2.,
                        end: 6.,
                        text: "回声".into(),
                        ..Default::default()
                    }],
                    ..Default::default()
                },
                LoadedLine {
                    start: 3.,
                    end: 4.,
                    text: "河".into(),
                    ..Default::default()
                },
                LoadedLine {
                    start: 4.,
                    end: 6.,
                    text: "光".into(),
                    ..Default::default()
                },
            ],
        });
        for (time, expected) in [
            (1.5, false),
            (2.45, true),
            (5.5, true),
            (7., false),
            (2.1, true),
        ] {
            view.submit(Some(&song), time, 9., time, true, false);
            let present = view.0.borrow().lines.iter().any(|row| {
                row.text == ['回' as u16, '声' as u16]
                    && row.start <= time as f32
                    && row.release > time as f32
            });
            assert_eq!(present, expected, "secondary at {time}");
        }
    }

    #[test]
    fn completed_wall_marks_keep_their_pressure_across_reveal_modes() {
        let line = LoadedLine {
            start: 0.4,
            end: 3.08,
            text: "第七站 Platform 07".into(),
            words: vec![
                (0.40, 0.88, "第".into()),
                (0.88, 1.27, "七".into()),
                (1.27, 1.69, "站".into()),
                (1.70, 2.27, "Platform".into()),
                (2.29, 3.00, "07".into()),
            ],
            ..Default::default()
        };
        let auto = Line::new(0, &line, None, 40.);
        // Include the native nib-width branch, not just pigment density.
        assert!(auto.marks[..3].iter().all(|m| m.pressure > 1.018));
        assert_ne!(auto.marks[0].pressure, auto.marks[1].pressure);
        for mode in [Reveal::Character, Reveal::Word, Reveal::Line] {
            let other = Line::compose(0, &line, None, 40., mode);
            assert_ne!(auto.marks[0].duration, other.marks[0].duration);
            assert_eq!(auto.marks.len(), other.marks.len());
            for (a, b) in auto.marks.iter().zip(&other.marks) {
                assert_eq!(
                    (a.offset, a.units, a.roman, a.left, a.width, a.pressure),
                    (b.offset, b.units, b.roman, b.left, b.width, b.pressure),
                    "{mode:?}"
                );
            }
        }
    }

    #[test]
    fn pen_paused_switch_rebuilds_same_text_and_restores_word_layout() {
        let layer = Layer::default();
        let song = Arc::new(LoadedLyrics {
            word_timed: true,
            lines: vec![LoadedLine {
                start: 1.,
                end: 7.,
                text: "回声 Echo".into(),
                words: vec![(1., 2., "回声".into()), (3., 5., "Echo".into())],
                ..Default::default()
            }],
        });
        for (mode, count, letter) in [
            (Reveal::Auto, 3, false),
            (Reveal::Stroke, 6, true),
            (Reveal::Character, 3, true),
            (Reveal::Word, 3, false),
            (Reveal::Line, 3, false),
            (Reveal::Auto, 3, false),
        ] {
            layer.submit(Some(&song), 3.25, 10., 3.25, mode, false);
            let state = layer.0.borrow();
            let line = &state.lines[0];
            assert_eq!(line.marks.len(), count, "{mode:?}");
            assert_eq!(line.stamps[4] > line.stamps[3], letter, "{mode:?}");
            assert_eq!(state.reveal, mode != Reveal::Line);
            assert_eq!(
                line.stamps[0] == line.stamps[1],
                matches!(mode, Reveal::Word | Reveal::Line)
            );
        }
    }

    #[test]
    fn pen_two_answers_do_not_move_when_the_other_part_enters_and_leaves() {
        let layer = Layer::default();
        let song = Arc::new(LoadedLyrics {
            word_timed: true,
            lines: vec![LoadedLine {
                start: 1.,
                end: 7.,
                text: "山".into(),
                background_vocals: vec![
                    folia_core::BackgroundVocal {
                        start: 2.,
                        end: 6.,
                        text: "远".into(),
                        ..Default::default()
                    },
                    folia_core::BackgroundVocal {
                        start: 3.,
                        end: 4.,
                        text: "近".into(),
                        ..Default::default()
                    },
                ],
                ..Default::default()
            }],
        });
        for t in [2.5, 3.4, 5., 3.1] {
            layer.submit(Some(&song), t, 9., t, true, false);
            let state = layer.0.borrow();
            assert_eq!(
                state
                    .lines
                    .iter()
                    .find(|l| l.text == ['远' as u16])
                    .unwrap()
                    .voice,
                2
            );
            if (3.0..4.0).contains(&t) {
                assert_eq!(
                    state
                        .lines
                        .iter()
                        .find(|l| l.text == ['近' as u16])
                        .unwrap()
                        .voice,
                    3
                );
            }
        }
    }

    #[test]
    fn automatic_interludes_do_not_flip_the_composition() {
        let view = Layer::default();
        let song = Arc::new(LoadedLyrics {
            word_timed: false,
            lines: [
                "......",
                "倒数最后一秒",
                "穿过城市的背面",
                "......",
                "把风声调大",
            ]
            .into_iter()
            .enumerate()
            .map(|(i, text)| LoadedLine {
                text: text.into(),
                start: i as f64,
                end: i as f64 + 0.95,
                ..Default::default()
            })
            .collect(),
        });
        view.submit(Some(&song), 0.5, 6., 0.5, true, false);
        assert!(view.0.borrow().lines.is_empty());
        view.submit(Some(&song), 1.3, 6., 1.3, true, false);
        assert_eq!(view.0.borrow().lines[0].index, 0);
        view.submit(Some(&song), 4.3, 6., 4.3, true, false);
        assert_eq!(view.0.borrow().lines[1].index, 2);
    }

    #[test]
    fn seeking_and_track_changes_discard_obsolete_ink() {
        let view = Layer::default();
        let song = |text: &str| {
            Arc::new(LoadedLyrics {
                word_timed: false,
                lines: (0..5)
                    .map(|i| LoadedLine {
                        start: (i * 3) as f64,
                        end: (i * 3 + 2) as f64,
                        text: text.to_owned(),
                        ..Default::default()
                    })
                    .collect(),
            })
        };
        let (a, b) = (song("三"), song("二"));
        view.submit(Some(&a), 10., 22., 10., true, false);
        assert_eq!(view.0.borrow().lines[0].index, 2);
        view.submit(Some(&a), 10., 22., 1., true, false);
        let light = view.0.borrow().light;
        assert_eq!(view.0.borrow().lines.len(), 1);
        view.submit(Some(&b), 10., 22., 1., true, false);
        assert_eq!(view.0.borrow().light, light);
        assert_eq!(view.0.borrow().lines[0].text, ['二' as u16]);
        view.submit(Some(&b), 10., 22., 10., true, true);
        assert!(!view.0.borrow().reveal);
        assert_eq!(view.0.borrow().lines.len(), 1);
        view.submit(None, 10., 22., 10., true, false);
        assert!(view.0.borrow().lines.is_empty());
    }
}

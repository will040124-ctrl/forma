//! Paint the non-interactive text of a virtual row in one layout slot.
//! GPUI still shapes the exact font, including fallback glyphs and kerning.
use super::*;
use gpui::{App, Bounds, ContentMask, Pixels, TextAlign, TextRun, TruncateFrom, point, size};

pub(super) struct SongText {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub quality: String,
    pub time: String,
    pub primary: u32,
    pub secondary: u32,
    pub current: bool,
}

impl SongText {
    pub fn element(self, c: Columns) -> impl IntoElement {
        canvas(
            |_, _, _| (),
            move |bounds, _, w, cx| self.paint(c, bounds, w, cx),
        )
        .flex_1()
        .min_w_0()
        .h_full()
    }

    fn paint(self, c: Columns, area: Bounds<Pixels>, w: &mut Window, cx: &mut App) {
        if !area.intersects(&w.content_mask().bounds) {
            return;
        }
        let [_, artist, album, quality, time] = c.text_starts(area.size.width.into());
        let face = w.text_style().font();
        let mut label = |text: String,
                         x: f32,
                         width: f32,
                         dy: f32,
                         font_size: f32,
                         title: bool,
                         clock: bool| {
            if width <= 0. || text.is_empty() {
                return;
            }
            let text = single_line(text);
            let mut font = if clock {
                gpui::font("Consolas")
            } else {
                face.clone()
            };
            if title {
                font.weight = if self.current {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                };
            }
            let size_px = px(font_size);
            let run = TextRun {
                len: text.len(),
                font: font.clone(),
                color: rgb(if title { self.primary } else { self.secondary }).into(),
                ..Default::default()
            };
            let mut line =
                w.text_system()
                    .shape_line(text.clone(), size_px, std::slice::from_ref(&run), None);
            if line.width() > px(width) {
                let mut wrapper = cx.text_system().line_wrapper(font, size_px);
                let (short, runs) = wrapper.truncate_line(
                    text,
                    px(width),
                    "…",
                    std::slice::from_ref(&run),
                    TruncateFrom::End,
                );
                line = w.text_system().shape_line(short, size_px, &runs, None);
            }
            let line_height = px(font_size * 1.35);
            let origin =
                area.origin + point(px(x), (area.size.height - line_height) * 0.5 + px(dy));
            let mask = (line.width() > px(width)).then_some(ContentMask {
                bounds: Bounds::new(
                    area.origin + point(px(x), px(0.)),
                    size(px(width), area.size.height),
                ),
            });
            w.with_content_mask(mask, |w| {
                let _ = line.paint(origin, line_height, TextAlign::Left, None, w, cx);
            });
        };
        let narrow = c.artist == 0.;
        let name = artist - c.gap;
        label(
            self.title,
            0.,
            name,
            if narrow { -9. } else { 0. },
            14.,
            true,
            false,
        );
        if narrow {
            let sub = if c.album > 0. || self.album.trim().is_empty() {
                self.artist
            } else if self.artist.trim().is_empty() {
                self.album.clone()
            } else {
                format!("{}  ·  {}", self.artist, self.album)
            };
            label(sub, 0., name, 10., 11.5, false, false);
        } else {
            label(self.artist, artist, c.artist, 0., 12.5, false, false);
        }
        label(self.album, album, c.album, 0., 12.5, false, false);
        let dense = c.quality == 0.;
        label(
            self.time,
            time,
            c.duration,
            if dense { -8. } else { 0. },
            12.,
            false,
            true,
        );
        if dense {
            label(self.quality, time, c.duration, 9., 10.5, false, false);
        } else {
            label(self.quality, quality, c.quality, 0., 11.5, false, false);
        }
    }
}

// Multi-line tags from imported files must never spill into the next song.
fn single_line(value: String) -> gpui::SharedString {
    if value.contains(['\n', '\r']) {
        value.replace(['\n', '\r'], " ").into()
    } else {
        value.into()
    }
}

#[test]
fn artist_tags_can_contain_mixed_scripts_and_newlines() {
    assert_eq!(
        &*single_line("海岸\r\nMüller\n夜".into()),
        "海岸  Müller 夜"
    );
}

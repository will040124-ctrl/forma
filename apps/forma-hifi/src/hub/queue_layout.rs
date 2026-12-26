//! Use one set of widths for the table header and virtual rows. During the
//! transition back to the canvas the original two-column preview takes over.
use super::*;

pub(super) struct Entry {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub seconds: f64,
    pub action: QAction,
}

impl Entry {
    pub fn local(track: Option<&forma_library::Track>, action: QAction) -> Self {
        Self {
            title: track.map_or_else(|| crate::i18n::text("曲目不可用", "Track unavailable").into(), |t| t.title.clone()),
            artist: track.map_or_else(String::new, |t| t.artist.clone()),
            album: track.map_or_else(String::new, |t| t.album.clone()),
            seconds: track.map_or(0., |t| t.duration),
            action,
        }
    }

    pub fn online(song: &netease::OnlineSong, action: QAction) -> Self {
        Self {
            title: song.title.clone(),
            artist: song.artist.clone(),
            album: song.album.clone(),
            seconds: song.duration,
            action,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Columns {
    width: f32,
    edits: bool,
}

impl Columns {
    pub fn new(width: f32, edits: bool) -> Self {
        Self { width, edits }
    }

    fn artist(self) -> bool {
        self.width >= if self.edits { 470. } else { 360. }
    }

    pub(super) fn album(self) -> bool {
        self.width >= if self.edits { 690. } else { 580. }
    }

    fn duration(self) -> bool {
        self.width >= if self.edits { 360. } else { 300. }
    }

    pub fn cells(
        self,
        p: ControlPalette,
        labels: [String; 5],
        header: bool,
        actions: Option<gpui::AnyElement>,
    ) -> gpui::Div {
        let [number, title, artist, album, time] = labels;
        let cell = |text: String| {
            div()
                .min_w_0()
                .truncate()
                .text_size(px(if header { 11.5 } else { 12.5 }))
                .text_color(rgb(p.text_muted))
                .child(text)
        };
        let show_artist = self.artist();
        let title = if show_artist || header || artist.is_empty() {
            title
        } else {
            format!("{title}  ·  {artist}")
        };
        div()
            .w_full()
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(10.))
            .child(
                cell(number)
                    .w(px(if self.width > 520. { 42. } else { 28. }))
                    .flex_none(),
            )
            .child(cell(title).flex_1().when(!header, |d| {
                d.text_size(px(14.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(p.text))
            }))
            .when(show_artist, |row| {
                row.child(cell(artist).w(px(self.width * 0.21)).flex_none())
            })
            .when(self.album(), |row| {
                row.child(cell(album).w(px(self.width * 0.24)).flex_none())
            })
            .when(self.duration(), |row| {
                row.child(cell(time).text_right().w(px(46.)).flex_none())
            })
            .when(self.edits, |row| {
                row.child(
                    div()
                        .flex()
                        .justify_end()
                        .w(px(90.))
                        .flex_none()
                        .children(actions),
                )
            })
    }

    pub fn header(self, p: ControlPalette, radio: bool) -> gpui::Div {
        self.cells(
            p,
            [
                "#",
                crate::i18n::text("曲目", "Track"),
                if radio && !self.album() {
                    crate::i18n::text("推荐依据", "Why this track")
                } else {
                    crate::i18n::text("歌手", "Artist")
                },
                if radio { crate::i18n::text("推荐依据", "Why this track") } else { crate::i18n::text("专辑", "Album") },
                crate::i18n::text("时长", "Time"),
            ]
            .map(String::from),
            true,
            None,
        )
        .flex_none()
        .h(px(28.))
        .border_b_1()
        .border_color(rgba((p.text << 8) | 0x16))
    }
}

#[test]
fn queue_columns_leave_room_for_titles() {
    for edits in [false, true] {
        for width in 260..=1600 {
            let c = Columns::new(width as f32, edits);
            let mut fixed = 20. + if width > 520 { 52. } else { 38. };
            if edits {
                fixed += 100.;
            }
            if c.artist() {
                fixed += c.width * 0.21 + 10.;
            }
            if c.album() {
                fixed += c.width * 0.24 + 10.;
            }
            if c.duration() {
                fixed += 56.;
            }
            assert!(c.width - fixed >= 92.);
        }
    }
}

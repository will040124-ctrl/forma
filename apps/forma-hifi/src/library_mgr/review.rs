//! Read-only review of the catalog already in memory. Tag edits and rescans
//! replace the album shelf, including a rescan with the same number of tracks.
use super::*;
use std::sync::Weak;

const PAGE: usize = 8;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Field {
    #[default]
    All,
    Title,
    Artist,
    Album,
    Number,
}

impl Field {
    const FIELDS: [Self; 4] = [Self::Title, Self::Artist, Self::Album, Self::Number];

    fn label(self) -> &'static str {
        match self {
            Self::All => t("全部", "All"),
            Self::Title => t("标题", "Title"),
            Self::Artist => t("艺术家", "Artist"),
            Self::Album => t("专辑", "Album"),
            Self::Number => t("音轨号", "Track no."),
        }
    }

    fn missing(self, track: &Track) -> bool {
        match self {
            Self::All => Self::FIELDS.into_iter().any(|field| field.missing(track)),
            Self::Title => matches!(track.title.trim(), "" | "未知曲目"),
            Self::Artist => track.artist.trim().is_empty(),
            Self::Album => track.album.trim().is_empty(),
            Self::Number => track.track_no == 0,
        }
    }
}

fn missing_fields(track: &Track) -> String {
    Field::FIELDS
        .into_iter()
        .filter(|field| field.missing(track))
        .map(Field::label)
        .collect::<Vec<_>>()
        .join(" · ")
}

fn display_path(track: &Track) -> String {
    let path = track.path.display();
    match track.cue_start {
        Some(seconds) => format!("{path} · CUE {seconds:.3}s"),
        None => path.to_string(),
    }
}

#[derive(Default)]
pub(super) struct Review {
    shelf: Weak<Vec<crate::hub::AlbumGroup>>,
    groups: [Vec<usize>; Field::FIELDS.len() + 1],
    filter: Field,
    page: usize,
}

impl Review {
    fn refresh(&mut self, tracks: &[Track], shelf: &Arc<Vec<crate::hub::AlbumGroup>>) {
        let current = Arc::downgrade(shelf);
        if self.shelf.ptr_eq(&current) {
            return;
        }
        self.shelf = current;
        self.page = 0;
        self.groups = Default::default();
        for (i, track) in tracks.iter().enumerate() {
            let mut any = false;
            for field in Field::FIELDS {
                if field.missing(track) {
                    self.groups[field as usize].push(i);
                    any = true;
                }
            }
            if any {
                self.groups[Field::All as usize].push(i);
            }
        }
    }

    fn rows(&self) -> &[usize] {
        let group = &self.groups[self.filter as usize];
        let start = self.page.saturating_mul(PAGE).min(group.len());
        &group[start..(start + PAGE).min(group.len())]
    }
}

impl AppState {
    pub(super) fn render_metadata_review(
        &mut self,
        p: ControlPalette,
        m: forma_ui::ControlMetrics,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.library_mgr
            .review
            .refresh(&self.tracks, &self.album_shelf);
        let review = &self.library_mgr.review;
        let count = review.groups[review.filter as usize].len();
        let pages = count.div_ceil(PAGE).max(1);
        let page = review.page;
        let note = |text: String| {
            div()
                .text_size(px(12.))
                .text_color(rgb(p.glass_text_muted()))
                .child(text)
        };
        let mut filters = div().flex().flex_wrap().items_center().gap(px(5.));
        for field in std::iter::once(Field::All).chain(Field::FIELDS) {
            let n = review.groups[field as usize].len();
            filters = filters.child(
                crate::hub::collection_filter_chip(
                    format!("metadata:filter:{field:?}"),
                    &format!("{} {n}", field.label()),
                    review.filter == field,
                    true,
                    p,
                    self.reduced,
                )
                .on_click(cx.listener(move |s, _, _, cx| {
                    cx.stop_propagation();
                    s.library_mgr.review.filter = field;
                    s.library_mgr.review.page = 0;
                    cx.notify();
                })),
            );
        }
        let mut controls = div().flex().flex_wrap().items_center().gap(px(6.));
        if pages > 1 {
            for (back, label, icon) in [
                (true, t("上一页", "Previous page"), IconKind::ChevronLeft),
                (false, t("下一页", "Next page"), IconKind::ChevronRight),
            ] {
                controls = controls.child(
                    Button::new(
                        ElementId::named_usize("metadata:page", usize::from(back)),
                        label,
                    )
                    .with_icon(IconSource::builtin(icon), 13.)
                    .square(true)
                    .disabled(if back { page == 0 } else { page + 1 >= pages })
                    .on_click(cx.listener(move |s, _, _, cx| {
                        cx.stop_propagation();
                        s.library_mgr.review.page = if back {
                            page.saturating_sub(1)
                        } else {
                            (page + 1).min(pages - 1)
                        };
                        cx.notify();
                    }))
                    .into_animated_element(p, m, self.reduced),
                );
            }
            controls = controls.child(note(format!("{} / {pages}", page + 1)));
        }
        if count > 0 {
            controls = controls.child(
                Button::new("metadata:copy".into(), t("复制本页清单", "Copy this page"))
                    .variant(ButtonVariant::Tinted)
                    .on_click(cx.listener(|s, _, _, cx| {
                        cx.stop_propagation();
                        let review = &s.library_mgr.review;
                        if !review.shelf.ptr_eq(&Arc::downgrade(&s.album_shelf)) {
                            cx.notify();
                            return;
                        }
                        let lines: Vec<_> = review
                            .rows()
                            .iter()
                            .filter_map(|&i| s.tracks.get(i))
                            .map(|track| {
                                format!("• {} — {}", missing_fields(track), display_path(track))
                            })
                            .collect();
                        if !lines.is_empty() {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                lines.join("\r\n"),
                            ));
                            s.show_toast(
                                t(
                                    "已复制缺项与文件路径",
                                    "Copied missing fields and file paths",
                                ),
                                s.palette().accent,
                                cx,
                            );
                        }
                    }))
                    .into_animated_element(p, m, self.reduced),
            );
        }
        let mut body = div()
            .id(ElementId::Name(format!("metadata:rows:{:?}:{page}", review.filter).into()))
            .w_full().max_h(px((self.vh - 276.).clamp(105., 360.))).overflow_y_scroll()
            .flex().flex_col().gap(px(8.))
            .child(note(t("只检查曲库索引，不改动音频。文件名推断出的信息也算已填写，同一首歌可能缺少多项资料。",
                "Read-only catalog check. Values inferred from filenames count as present. A track may appear in several groups.").into()).flex_none())
            .child(filters.flex_none());
        if count == 0 {
            body = body.child(
                note(
                    if self.scan_rx.is_some() {
                        t(
                            "扫描中，结果将在扫描结束后更新。",
                            "Scanning. Results will update when the scan finishes.",
                        )
                    } else if self.tracks.is_empty() {
                        t(
                            "添加曲库目录后即可检查资料。",
                            "Add a music folder to check its metadata.",
                        )
                    } else {
                        t("这一组没有资料缺项。", "No missing fields in this group.")
                    }
                    .into(),
                )
                .py(px(12.)),
            );
        } else {
            body = body.child(controls.flex_none());
        }
        for &i in review.rows() {
            let Some(track) = self.tracks.get(i) else {
                continue;
            };
            let path = track.path.clone();
            let name = if Field::Title.missing(track) {
                track
                    .path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            } else {
                track.title.clone()
            };
            body = body.child(
                div()
                    .w_full()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(9.))
                    .py(px(6.))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .text_color(rgb(p.text))
                                    .truncate()
                                    .child(name),
                            )
                            .child(
                                note(missing_fields(track))
                                    .text_color(rgb(p.accent))
                                    .truncate(),
                            )
                            .child(note(display_path(track)).truncate()),
                    )
                    .child(
                        Button::new(
                            ElementId::named_usize("metadata:locate", i),
                            t("定位文件", "Show in folder"),
                        )
                        .with_icon(IconSource::builtin(IconKind::Folder), 15.)
                        .square(true)
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.stop_propagation();
                            cx.reveal_path(&path);
                        }))
                        .into_animated_element(p, m, self.reduced),
                    ),
            );
        }
        body.into_any_element()
    }
}

#[cfg(all(test, windows))]
#[test]
fn missing_metadata_counts_groups_once_and_rechecks_replaced_catalogs() {
    let mut first = crate::hub::native_preview::demo_track();
    first.artist = " ".into();
    first.track_no = 0;
    let mut second = first.clone();
    second.cue_start = Some(60.);
    second.album.clear();
    let mut review = Review::default();
    let mut tracks = vec![first, second];
    let shelf = Arc::new(Vec::new());
    review.refresh(&tracks, &shelf);
    assert_eq!(review.rows(), [0, 1]);
    assert_eq!(review.groups[Field::Artist as usize], [0, 1]);
    assert_eq!(review.groups[Field::Number as usize], [0, 1]);
    assert_eq!(review.groups[Field::Album as usize], [1]);
    assert_ne!(display_path(&tracks[0]), display_path(&tracks[1]));
    tracks[0] = crate::hub::native_preview::demo_track();
    review.refresh(&tracks, &Arc::new(Vec::new()));
    assert_eq!(review.rows(), [1]);
}

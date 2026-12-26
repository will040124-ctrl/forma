//! The shelf intersects three filters. “Any quality” only clears the first.
use super::*;
use forma_ui::{ControlFeedback, SurfaceInset, paint_surface_inset};

const RATE: u32 = 96_000;
const CORNER: f32 = 7.;
const ANY_ID: &str = "hub:filter:q:全部";
pub(super) const ROW_GAP: f32 = 3.;

enum Filter {
    Quality(QualityFilter),
    Rate,
    Codec(String),
}

fn quality_label(quality: QualityFilter) -> &'static str {
    match quality {
        QualityFilter::All => phrase("音质不限", "Any quality"),
        QualityFilter::HiRes => "Hi-Res",
        QualityFilter::Lossless => phrase("无损", "Lossless"),
        QualityFilter::Lossy => phrase("有损", "Lossy"),
    }
}

fn rate_label(hz: u32) -> String {
    format!("≥ {} kHz", rate_khz(hz))
}

fn summary(quality: QualityFilter, rate: Option<u32>, codec: Option<&str>) -> String {
    [
        (quality != QualityFilter::All).then(|| quality_label(quality).to_owned()),
        rate.map(rate_label),
        codec.map(str::to_owned),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join("  +  ")
}

impl ShelfCache {
    fn codec_options(&mut self, tracks: &[forma_library::Track]) -> &[String] {
        self.codecs.get_or_insert_with(|| {
            tracks.iter().map(|t| t.spec.codec.to_ascii_uppercase())
                .filter(|c| !c.is_empty()).collect::<BTreeSet<_>>()
                .into_iter().take(4).collect()
        })
    }
}

fn wraps(width: f32, language: crate::i18n::Language, codecs: &[String]) -> bool {
    use crate::i18n::Language::*;
    // Include the full reset label even when it is currently hidden. The
    // first selection must never move the option away from the pointer.
    let fixed = match language {
        Chinese => 438.,
        English => 496.,
        Japanese => 510.,
        German => 592.,
    };
    let formats: f32 = codecs.iter().map(|c| 33. + 8. * c.chars().count() as f32).sum();
    width < fixed + formats
}

impl AppState {
    pub(super) fn wrap_shelf_filters(&mut self, width: f32) -> bool {
        wraps(width, crate::i18n::current(), self.shelf_cache.codec_options(&self.tracks))
    }

    pub(super) fn unfiltered_shelf_count(&self, view: CollectionView, visible: usize) -> usize {
        match view {
            CollectionView::Albums => self.album_shelf.len(),
            CollectionView::Artists => self.artist_shelf.len(),
            CollectionView::Folders => self.folder_shelf.len(),
            // The first local playlist is always the built-in liked songs.
            CollectionView::LocalPlaylists => self.playlist_store.playlists.len() + 1,
            CollectionView::SmartPlaylists => visible,
        }
    }

    fn toggle_shelf_filter(&mut self, filter: &Filter, cx: &mut Context<Self>) {
        match filter {
            Filter::Quality(q) => {
                self.quality_filter = if self.quality_filter == *q {
                    QualityFilter::All
                } else {
                    *q
                };
            }
            Filter::Rate => self.rate_filter = self.rate_filter.is_none().then_some(RATE),
            Filter::Codec(codec) => {
                self.codec_filter = (self.codec_filter.as_ref() != Some(codec)).then(|| codec.clone());
            }
        }
        self.hub_album = None;
        self.hub_detail_closing = false;
        self.hub_shelf_scroll = gpui::ScrollHandle::new();
        self.trigger_collection_reveal();
        cx.notify();
    }

    pub(super) fn collection_filters(
        &mut self,
        compact: bool,
        has_filters: bool,
        wrap: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let p = self.palette();
        let reduced = self.reduced;
        let codecs = self.shelf_cache.codec_options(&self.tracks);
        let separator = || (None, div().flex_none().w(px(1.)).h(px(14.))
            .mx(px(if compact { 3. } else { 6. })).bg(rgba(p.elevation().hairline)).into_any_element());
        let mut option = |id: &str, label: &str, selected: bool, filter: Filter| {
            // The default is still the checked value in the quality group,
            // but only actual constraints make a recess and get a check.
            let unrestricted = matches!(filter, Filter::Quality(QualityFilter::All));
            let applied = selected && !unrestricted;
            let focus = self.focus.get(id, cx).tab_stop(true);
            let target = focus.clone();
            let ink = if applied { p.text } else { p.glass_text_muted() };
            let motion = ReliefMotion::default();
            let seat = motion.clone();
            let symbol = if unrestricted {
                Some((IconKind::Filter, ink))
            } else {
                applied.then_some((IconKind::Check, p.accent))
            };
            // Keep the same advance for the check, label and touch target.
            let legend = div().flex().items_center().gap(px(3.))
                .child(div().flex_none().size(px(11.)).when_some(symbol, |slot, (kind, color)| {
                    slot.child(Icon::builtin(kind, 11., color)
                        .relief(motion.clone(), p).into_element())
                }))
                .child(motion.lettering(label, ink, p));
            let key = div().id(ElementId::Name(id.to_owned().into())).relative()
                .role(gpui::Role::CheckBox).aria_label(label.to_owned())
                .aria_toggled(if selected { gpui::Toggled::True } else { gpui::Toggled::False })
                .track_focus(&focus).tab_index(0).cursor_pointer()
                .h(px(FILTER_HEIGHT)).flex_none().flex().items_center()
                .pl(px(if compact { 3. } else { 5. })).pr(px(if compact { 6. } else { 9. }))
                .whitespace_nowrap().text_size(px(11.5)).font_weight(FontWeight::MEDIUM)
                .rounded(px(CORNER)).border_1().border_color(rgba(0))
                .focus_visible(move |s| s.border_color(rgb(p.focus_ring)))
                .relief_feedback_with_focus(p, applied, reduced, ReliefKind::Inscription, motion.clone(), &focus)
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    focus.focus(window, cx);
                    cx.stop_propagation();
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.toggle_shelf_filter(&filter, cx);
                }))
                .child(canvas(|_, _, _| (), move |bounds, _, window, _| {
                    let pose = seat.pose();
                    let inset = SurfaceInset::choice(!p.is_dark(), pose.depth, pose.hover);
                    paint_surface_inset(window, bounds, CORNER, inset);
                }).absolute().inset_0())
                .child(motion.wrap(legend));
            (Some(target), key.into_any_element())
        };
        let mut entries = Vec::with_capacity(7 + codecs.len());
        for (q, id) in [
            (QualityFilter::All, ANY_ID),
            (QualityFilter::HiRes, "hub:filter:q:Hi-Res"),
            (QualityFilter::Lossless, "hub:filter:q:无损"),
            (QualityFilter::Lossy, "hub:filter:q:有损"),
        ] {
            entries.push(option(id, quality_label(q), self.quality_filter == q, Filter::Quality(q)));
        }
        let qualities = if wrap {
            Some(div().flex_none().flex().items_center().gap(px(2.))
                .children(entries.drain(..).map(|(_, key)| key)))
        } else {
            entries.push(separator());
            None
        };
        entries.push(option(
            "hub:filter:rate96", &rate_label(self.rate_filter.unwrap_or(RATE)),
            self.rate_filter.is_some(), Filter::Rate,
        ));
        if !codecs.is_empty() {
            entries.push(separator());
            for codec in codecs.iter() {
                entries.push(option(
                    &format!("hub:filter:codec:{codec}"), codec,
                    self.codec_filter.as_ref() == Some(codec), Filter::Codec(codec.clone()),
                ));
            }
        }
        let scroll = self.library_nav.shelf_filters.clone();
        let (targets, keys): (Vec<_>, Vec<_>) = entries.into_iter().unzip();
        let row = div().id("hub:library:filters")
            .flex_initial().min_w_0().flex().items_center().gap(px(2.)).overflow_x_scroll()
            .track_scroll(&scroll).children(keys);
        // Before the row clamps its scroll offset, reveal the focused key
        // using the same child indices, including any separators.
        let reveal = canvas(move |_, w, _| {
            if w.last_input_was_keyboard()
                && let Some(i) = targets.iter().position(|f| f.as_ref().is_some_and(|f| f.is_focused(w)))
            {
                scroll.scroll_to_item(i);
            }
        }, |_, _, _, _| {}).absolute().inset_0();
        // Stay next to the last option on wide shelves, outside the scroll
        // viewport when space runs out. Never scroll the reset action away.
        let strip = div().relative().w_full().flex().items_center().gap(px(8.)).child(reveal).child(row)
            .when(has_filters, |d| d.child(self.clear_shelf_filters(false, cx)));
        match qualities {
            Some(quality) => div().w_full().flex_none().flex().flex_col().gap(px(ROW_GAP))
                .child(quality).child(strip),
            None => strip,
        }
    }

    fn clear_shelf_filters(&self, empty: bool, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let id = if empty { "hub:library:reset-filters" } else { "hub:filter:clear" };
        let focus = self.focus.get(id, cx);
        Button::new(id.into(), phrase("清除筛选", "Clear filters"))
            .focus(&focus)
            .leading_icon(IconSource::builtin(IconKind::Close), if empty { 13. } else { 11. })
            .variant(if empty { ButtonVariant::Elevated } else { ButtonVariant::Tinted })
            .on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                // Both reset actions disappear on activation.
                this.library_nav.shelf_filters.scroll_to_item(0);
                this.focus.get(ANY_ID, cx).focus(window, cx);
                this.reset_collection_filters(cx);
            }))
            .into_animated_element(self.palette(), self.metrics(), self.reduced)
            .flex_none()
            .when(!empty, |d| d.h(px(FILTER_HEIGHT)).py_0().px(px(6.)).text_size(px(11.5)))
    }

    pub(super) fn empty_filtered_shelf(&self, height: f32, cx: &mut Context<Self>) -> gpui::Div {
        let p = self.palette();
        let stacked = height >= 136.;
        let details = summary(self.quality_filter, self.rate_filter, self.codec_filter.as_deref());
        div().size_full().flex().items_center().justify_center().gap(px(16.))
            .when(stacked, |d| d.flex_col().pb(px((height - 124.) * 0.2)))
            .child(div().flex().flex_col().min_w_0().max_w_full().gap(px(5.))
                .when(stacked, |d| d.items_center())
                .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(p.text)).child(phrase("没有匹配的曲目", "No matching tracks")))
                .child(div().max_w_full().truncate().text_size(px(12.))
                    .text_color(rgb(p.glass_text_muted())).child(details)))
            .child(self.clear_shelf_filters(true, cx))
    }
}

#[test]
fn unrestricted_quality_is_not_an_active_filter() {
    assert_eq!(summary(QualityFilter::All, None, None), "");
    assert_eq!(summary(QualityFilter::All, Some(RATE), None), "≥ 96 kHz");
    assert_eq!(summary(QualityFilter::All, None, Some("FLAC")), "FLAC");
    assert_eq!(
        summary(QualityFilter::HiRes, Some(RATE), Some("FLAC")),
        "Hi-Res  +  ≥ 96 kHz  +  FLAC"
    );
}

#[test]
fn narrow_german_filters_reserve_space_before_selection_and_during_drawer_motion() {
    use crate::i18n::Language;
    let codecs = ["AAC", "ALAC", "FLAC", "OPUS"].map(str::to_owned);
    for h in [228., 322., 610.] {
        for detail in [0., 0.25, 0.5, 0.85, 1.] {
            let base = CollectionLayout::new(584., h, h, 1., detail);
            assert!(wraps(base.shelf_width, Language::German, &codecs[..1]));
            assert!(wraps(base.shelf_width, Language::German, &codecs));
            let layout = base.with_filter_wrap(true);
            assert!((layout.shelf_height + layout.controls - base.shelf_height - base.controls).abs() < 0.001);
            assert!(layout.shelf_height >= 50.);
            if detail == 0. {
                assert_eq!(layout.controls - base.controls, FILTER_HEIGHT + ROW_GAP);
            } else if detail == 1. {
                assert_eq!(layout.shelf_height, base.shelf_height);
            }
        }
    }
    for locale in Language::ALL {
        assert!(!wraps(1000., locale, &codecs));
    }
}

#[cfg(windows)]
#[gpui::test]
fn quality_reset_preserves_rate_and_codec_until_clear(cx: &mut gpui::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let app = cx.new(|cx| AppState::new(cx, dir.path().into()));
    app.update(cx, |s, cx| {
        s.scan_rx = None;
        let mut track = super::native_preview::demo_track();
        track.spec.sample_rate = 44_100;
        track.spec.codec = "flac".into();
        s.tracks = vec![track];
        s.rebuild_local_shelves();
        s.toggle_shelf_filter(&Filter::Quality(QualityFilter::Lossless), cx);
        s.toggle_shelf_filter(&Filter::Codec("FLAC".into()), cx);
        s.toggle_shelf_filter(&Filter::Rate, cx);
        s.toggle_shelf_filter(&Filter::Quality(QualityFilter::All), cx);
        assert_eq!(s.quality_filter, QualityFilter::All);
        assert_eq!(s.rate_filter, Some(RATE));
        assert_eq!(s.codec_filter.as_deref(), Some("FLAC"));
        assert_eq!(s.shelf_projection(CollectionView::Albums, true, cx).total, 0);
        assert_eq!(s.unfiltered_shelf_count(CollectionView::Albums, 0), 1);
        s.toggle_shelf_filter(&Filter::Rate, cx);
        assert_eq!(s.shelf_projection(CollectionView::Albums, true, cx).total, 1);
        s.toggle_shelf_filter(&Filter::Rate, cx);
        s.reset_collection_filters(cx);
        assert_eq!((s.quality_filter, s.rate_filter, s.codec_filter.as_deref()), (QualityFilter::All, None, None));
        assert_eq!(s.shelf_projection(CollectionView::Albums, false, cx).total, 1);
    });
}

#[cfg(windows)]
#[gpui::test]
fn wrapped_rate_and_four_codecs_stay_in_place_when_reset_appears(cx: &mut gpui::TestAppContext) {
    // 640 dp window minus both canvas gutters and the widest shelf padding.
    const WIDTH: f32 = 536.;
    struct Shelf(gpui::Entity<AppState>);
    impl gpui::Render for Shelf {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            self.0.update(cx, |s, cx| {
                let wrap = s.wrap_shelf_filters(WIDTH);
                assert!(wrap);
                div().size_full().child(s.collection_filters(true, s.rate_filter.is_some(), wrap, cx))
            })
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let app = cx.new(|cx| AppState::new(cx, dir.path().into()));
    let scroll = app.update(cx, |s, _| {
        s.scan_rx = None;
        s.reduced = true;
        s.shelf_cache.codecs = Some(["AAC", "ALAC", "FLAC", "OPUS"].map(str::to_owned).to_vec());
        s.library_nav.shelf_filters.clone()
    });
    let win = cx.open_window(gpui::size(px(WIDTH), px(120.)), |_, _| Shelf(app.clone()));
    cx.run_until_parked();
    let positions = || {
        assert_eq!(scroll.children_count(), 6); // rate, divider and four codecs
        assert!(scroll.max_offset().x <= px(1.));
        let first = scroll.bounds_for_item(0).unwrap();
        let last = scroll.bounds_for_item(5).unwrap();
        assert!(first.left() >= scroll.bounds().left());
        assert!(last.right() <= scroll.bounds().right() + px(1.));
        (first, last)
    };
    let before = positions();
    app.update(cx, |s, cx| s.toggle_shelf_filter(&Filter::Rate, cx));
    // Draw via the window handle so the root entity is free to render.
    let window: gpui::AnyWindowHandle = win.into();
    window.update(cx, |_, w, cx| {
        w.refresh();
        w.draw(cx).clear(cx);
    }).unwrap();
    assert_eq!(positions(), before);
}

#[cfg(windows)]
#[gpui::test]
fn narrow_shelf_reveals_focused_codec_and_returns_focus_after_reset(cx: &mut gpui::TestAppContext) {
    use gpui::{InputEvent, KeyUpEvent, Keystroke, size};

    struct Shelf(gpui::Entity<AppState>);
    impl gpui::Render for Shelf {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            self.0.update(cx, |s, cx| {
                let filtered = s.rate_filter.is_some() || s.codec_filter.is_some();
                div().id("test-shelf").size_full().flex().flex_col()
                    .track_focus(&s.immersive.stage_focus)
                    .on_key_down(cx.listener(AppState::handle_main_key))
                    .child(s.collection_filters(true, filtered, false, cx))
                    .when(s.rate_filter.is_some(), |d| d.child(
                        div().w_full().h(px(80.)).child(s.empty_filtered_shelf(80., cx))
                    ))
            })
        }
    }

    let dir = tempfile::tempdir().unwrap();
    let app = cx.new(|cx| AppState::new(cx, dir.path().into()));
    let rate = app.update(cx, |s, cx| {
        s.scan_rx = None;
        s.reduced = true;
        s.shelf_cache.codecs = Some(vec!["FLAC".into()]);
        s.focus.get("hub:filter:rate96", cx)
    });
    let win = cx.open_window(size(px(320.), px(150.)), |_, _| Shelf(app.clone()));
    cx.run_until_parked();
    win.update(cx, |_, w, cx| rate.focus(w, cx)).unwrap();
    let press = |cx: &mut gpui::TestAppContext, key: &'static str| {
        cx.simulate_keystrokes(win.into(), key);
        win.update(cx, |_, w, cx| {
            let up = KeyUpEvent { keystroke: Keystroke::parse(key).unwrap() };
            w.dispatch_event(up.to_platform_input(), cx);
            w.refresh();
        }).unwrap();
        cx.run_until_parked();
    };
    for key in ["space", "tab", "enter"] {
        press(cx, key);
    }
    win.update(cx, |_, w, cx| app.update(cx, |s, cx| {
        assert_eq!((s.rate_filter, s.codec_filter.as_deref()), (Some(RATE), Some("FLAC")));
        let scroll = &s.library_nav.shelf_filters;
        let last = scroll.bounds_for_item(scroll.children_count() - 1).unwrap();
        assert!(scroll.offset().x < px(0.));
        assert!(last.right() + scroll.offset().x <= scroll.bounds().right() + px(1.));
        assert!(s.focus.get("hub:filter:codec:FLAC", cx).is_focused(w));
    })).unwrap();
    press(cx, "tab");
    win.update(cx, |_, w, cx| app.update(cx, |s, cx| {
        assert!(s.focus.get("hub:filter:clear", cx).is_focused(w));
    })).unwrap();
    press(cx, "space");
    win.update(cx, |_, w, cx| app.update(cx, |s, cx| {
        assert!(s.focus.get(ANY_ID, cx).is_focused(w));
        assert_eq!(s.library_nav.shelf_filters.offset().x, px(0.));
        assert!(s.codec_filter.is_none() && s.rate_filter.is_none());
    })).unwrap();
}

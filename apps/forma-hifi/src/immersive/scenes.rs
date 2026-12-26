//! Monochrome marks for the lyric picker. They live in the UI layer so
//! choosing a new backdrop never changes their colour or redraws a scene.
use super::*;
use forma_ui::{ControlFeedback, ReliefKind, ReliefMotion};
use gpui::{Bounds, canvas, rgba, size};

#[derive(Clone, Copy)]
struct Mark {
    key: &'static str,
    svg: &'static [u8],
}

macro_rules! mark {
    ($name:literal) => {
        Mark {
            key: concat!("forma/scene-marks/", $name),
            svg: include_bytes!(concat!("../../resources/scenes/", $name, ".svg")),
        }
    };
    ($name:literal, $small:expr) => {
        if $small {
            Mark {
                key: concat!("forma/scene-marks/", $name, "-small"),
                svg: include_bytes!(concat!("../../resources/scenes/", $name, "-small.svg")),
            }
        } else {
            mark!($name)
        }
    };
}

fn mark_element(
    mark: Mark,
    ink: u32,
    nominal: f32,
    palette: ControlPalette,
    motion: ReliefMotion,
) -> Div {
    // The same mask is reused for every edge and face in the GPUI atlas.
    // Travel belongs to the host, including the key matrix's printed legend.
    div().size_full().child(
        canvas(
            |_, _, _| (),
            move |b, _, window, cx| {
                let side = b.size.width.min(b.size.height).min(px(nominal));
                motion.paint_svg_mask(
                    window,
                    cx,
                    Bounds::centered_at(b.center(), size(side, side)),
                    (mark.key.into(), mark.svg),
                    rgb(ink),
                    palette,
                );
            },
        )
        .size_full(),
    )
}

pub(crate) fn scene_sample(
    style: LyricStyle,
    small: bool,
    ink: u32,
    palette: ControlPalette,
    motion: ReliefMotion,
) -> Div {
    mark_element(scene_mark(style, small), ink, if small { 28. } else { 32. }, palette, motion)
}

fn scene_mark(style: LyricStyle, small: bool) -> Mark {
    use LyricStyle::*;
    match style {
        Roma => mark!("roma", small),
        Monet => mark!("monet", small),
        Album => mark!("album", small),
        Mad => mark!("mad", small),
        Coast => mark!("coast", small),
        Orbit => mark!("orbit", small),
        Journal => mark!("journal", small),
        Doom => mark!("doom", small),
        Nebbia => mark!("nebbia", small),
        _ => mark!("scroll", small),
    }
}

pub(super) fn element_sample(
    which: crate::music_map::MadElement,
    ink: u32,
    motion: ReliefMotion,
    palette: ControlPalette,
) -> impl IntoElement {
    use crate::music_map::MadElement::*;
    let artwork = match which {
        Auto => mark!("auto"),
        Sun => mark!("sun"),
        Orbit => mark!("ring"),
        Rift => mark!("rift"),
        Tide => mark!("tide"),
    };
    motion.wrap(mark_element(artwork, ink, 25., palette, motion.clone()))
}

fn caption(style: LyricStyle) -> &'static str {
    use crate::i18n::text;
    use LyricStyle::*;
    match style {
        Roma => text("罗马", "Roma"),
        Monet => text("莫奈", "Monet"),
        Album => text("取色", "Album"),
        Mad => "MAD",
        Coast => text("海风电车", "Coast"),
        Orbit => text("星轨纸页", "Orbit"),
        Journal => text("构筑手稿", "Journal"),
        Doom => text("留痕", "DOOM"),
        Nebbia => text("雾笺", "Mist"),
        _ => text("滚动", "Scroll"),
    }
}

// Move the focus ring without applying a scene or writing per-track settings.
// GPUI activates the focused option on an unmodified Enter/Space release.
pub(super) fn choice_target(key: &str, index: usize, len: usize, columns: usize) -> Option<usize> {
    if index >= len || columns == 0 { return None; }
    let next = match key {
        "right" => (index + 1) % len,
        "left" => (index + len - 1) % len,
        "down" if columns >= len => (index + 1) % len,
        "up" if columns >= len => (index + len - 1) % len,
        "down" | "up" => {
            let rows = len.div_ceil(columns);
            let step = if key == "down" { 1 } else { rows - 1 };
            let row = (index / columns + step) % rows;
            (row * columns + index % columns).min(len - 1)
        }
        "home" => 0,
        "end" => len - 1,
        _ => return None,
    };
    Some(next)
}

#[test]
fn choice_navigation_keeps_selection_separate_and_wraps_by_row() {
    assert_eq!(choice_target("up", 0, 5, 5), Some(4));
    assert_eq!(choice_target("down", 4, 5, 5), Some(0));
    assert_eq!(choice_target("down", 4, 9, 5), Some(8));
    assert_eq!(choice_target("up", 8, 9, 5), Some(3));
    assert_eq!(choice_target("right", 9, 10, 5), Some(0));
    assert_eq!(choice_target("left", 0, 10, 5), Some(9));
    assert_eq!(choice_target("home", 7, 10, 5), Some(0));
    assert_eq!(choice_target("end", 1, 10, 5), Some(9));
    for key in ["enter", "space", "tab", "escape"] {
        assert_eq!(choice_target(key, 0, 10, 5), None);
    }
}

// Measure the rows at rest and clip the reveal, keeping the icons stationary.
// The clip height follows the same reversible spring as the sheet. An item
// remains keyboard-accessible via its full name, even with a short caption.
impl AppState {
    pub(super) fn scene_gallery(&self, phase: f32, cx: &mut Context<Self>) -> AnyElement {
        let p = self.center_palette();
        let generation = self.playback_generation;
        let columns = LyricStyle::CURATED.len().div_ceil(2);
        let active = LyricStyle::CURATED
            .iter()
            .position(|s| *s == self.lyric_style)
            .unwrap_or(0);
        let expanded = self.immersive.picker == Some(0);
        let mut grid = div()
            .id("unified-scenes")
            .role(Role::RadioGroup)
            .aria_label(crate::i18n::text("歌词样式", "Lyric style"))
            .w_full()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(4.))
            .pb(px(8.));
        for (r, styles) in LyricStyle::CURATED.chunks(columns).enumerate() {
            let mut row = div().w_full().flex().flex_none().h(px(64.)).gap(px(3.));
            for (c, &style) in styles.iter().enumerate() {
                let index = r * columns + c;
                let checked = style == self.lyric_style;
                let ink = if checked { p.text } else { p.glass_text_muted() };
                let motion = ReliefMotion::default();
                let focus = self
                    .focus
                    .get(format!("gallery:{index}"), cx)
                    .tab_stop(expanded && index == active);
                let tile = div()
                    .id(format!("scene-{}", style.id()))
                    .relative()
                    .role(Role::RadioButton)
                    .aria_label(style.scene_label_zh())
                    .aria_toggled(if checked {
                        gpui::Toggled::True
                    } else {
                        gpui::Toggled::False
                    })
                    .track_focus(&focus)
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .items_center()
                    .p(px(3.))
                    .gap(px(3.))
                    .rounded(px(11.))
                    .border_1()
                    .border_color(rgba(0))
                    .when(expanded, |tile| {
                        tile.cursor_pointer()
                            .relief_feedback_with_focus(
                                p, checked, self.reduced, ReliefKind::Inscription, motion.clone(), &focus,
                            )
                            .focus_visible(move |s| s.border_color(rgb(p.focus_ring)))
                            .on_click(cx.listener(move |s, _: &ClickEvent, w, cx| {
                                cx.stop_propagation();
                                if s.playback_generation == generation
                                    && s.immersive.picker == Some(0)
                                {
                                    s.choose_lyric_scene(style, w, cx);
                                }
                            }))
                            .on_key_down(cx.listener(move |s, e: &KeyDownEvent, w, cx| {
                                let key = &e.keystroke;
                                if key.modifiers.modified() || s.immersive.picker != Some(0) {
                                    return;
                                }
                                if let Some(next) = choice_target(&key.key, index, LyricStyle::CURATED.len(), columns) {
                                    cx.stop_propagation();
                                    s.focus.get(format!("gallery:{next}"), cx).focus(w, cx);
                                }
                            }))
                    })
                    .child(div().w_full().h(px(36.)).flex_none().child(
                        motion.wrap(scene_sample(
                            style, false, if checked { p.accent } else { ink }, p, motion.clone(),
                        )),
                    ))
                    .child(
                        div()
                            .w_full()
                            .truncate()
                            .text_center()
                            .text_size(px(11.5))
                            .line_height(px(16.))
                            .font_weight(if checked {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(rgb(ink))
                            .child(motion.wrap(motion.lettering(caption(style), ink, p))),
                    );
                row = row.child(tile);
            }
            for _ in styles.len()..columns {
                row = row.child(div().flex_1().min_w_0().px(px(4.)));
            }
            grid = grid.child(row);
        }
        let t = phase.clamp(0., 1.);
        self.center_row("scenes", cx)
            .mb(px(-8. * (1. - t)))
            .child(div().w_full().h(px(140. * t)).overflow_hidden().child(grid.opacity(t)))
            .into_any_element()
    }
}

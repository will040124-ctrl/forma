//! The sheet supplies the glass. Only its current page has a shallow seat.
//! The shortcut rows share one pitch, one source of light and one hit area per action.
use super::*;
use crate::i18n::text as tr;
use forma_ui::{Checkbox, ControlFeedback, Icon, ReliefKind, ReliefMotion, SurfaceInset};
use gpui::{Bounds, MouseButton, Pixels, Stateful, Toggled, canvas, point, size};

#[cfg(test)]
mod tests;

fn seat(bounds: Bounds<Pixels>, count: usize, index: usize) -> Option<Bounds<Pixels>> {
    if index >= count || bounds.is_empty() {
        return None;
    }
    // Tabs reserves one logical pixel for keyboard focus on either side.
    let pitch = (bounds.size.width - px(2.)) / count as f32;
    let center = point(
        bounds.left() + px(1.) + pitch * (index as f32 + 0.5),
        bounds.center().y,
    );
    let width = (pitch - px(5.)).min(px(82.));
    let height = (bounds.size.height - px(5.)).min(px(30.));
    (width > px(0.) && height > px(0.)).then(|| Bounds::centered_at(center, size(width, height)))
}

pub(super) fn tab_seat(
    palette: ControlPalette,
    count: usize,
    index: usize,
    reduced: bool,
) -> gpui::Canvas<()> {
    canvas(
        |_, _, _| (),
        move |bounds, _, w, cx| {
            let Some(slot) = seat(bounds, count, index) else {
                return;
            };
            // A redirected choice settles in place. Never sweep a filled
            // rectangle over the intervening captions.
            let now = Instant::now();
            let reduced = reduced || cx.reduce_motion();
            let t = w.with_global_id("center:seat".into(), |id, w| {
                w.with_element_state(id, |prior: Option<(usize, Option<Instant>)>, _| {
                    let start = if reduced {
                        None
                    } else {
                        prior.and_then(|(old, since)| if old == index { since } else { Some(now) })
                    };
                    let t = start.map_or(1., |at| {
                        (now.duration_since(at).as_secs_f32() / 0.16).min(1.)
                    });
                    (t, (index, start.filter(|_| t < 1.)))
                })
            });
            if t < 1. {
                w.request_animation_frame();
            }
            let depth = 0.84 * (1. - (1. - t).powi(3));
            let mut cut = SurfaceInset::choice(!palette.is_dark(), depth, 0.);
            // Leave the centre transmissive. Define the cut by the opposing
            // walls, without another opaque chip, rim or background sample.
            cut.coverage *= 0.40;
            cut.polish *= 0.74;
            forma_ui::paint_surface_inset(w, slot, 8.5, cut);
        },
    )
    .absolute()
    .inset_0()
}

#[derive(Clone, Copy)]
enum Action {
    Search,
    Shuffle,
    #[cfg(windows)]
    Mini,
    Repeat,
    Desktop,
    Output,
}

impl Action {
    fn activate(self, s: &mut AppState, w: &mut Window, cx: &mut Context<AppState>) {
        match self {
            Self::Search => {
                s.close_control_center(cx);
                s.open_search(cx);
            }
            Self::Shuffle => s.toggle_shuffle(cx),
            #[cfg(windows)]
            Self::Mini => {
                // Return to the opener before Mini saves its previous focus.
                if s.immersive.sheet_open {
                    s.toggle_control_center(w, cx);
                    crate::desktop::toggle_mini(w, cx);
                }
            }
            Self::Repeat => s.cycle_repeat(cx),
            Self::Desktop => s.toggle_desktop_lyrics(w, cx),
            Self::Output => {
                s.cancel_eq_drag();
                s.immersive.sheet_tab = 4;
                s.immersive.picker = None;
                s.focus.get("center.quality.subtabs", cx).focus(w, cx);
                s.refresh_output_devices(cx);
                cx.notify();
            }
        }
    }

    fn button(
        self,
        s: &AppState,
        p: ControlPalette,
        narrow: bool,
        cx: &mut Context<AppState>,
    ) -> Stateful<Div> {
        let (id, label, glyph, toggled) = match self {
            Self::Search => (
                "center:search",
                tr("搜索", "Search"),
                IconKind::Search,
                None,
            ),
            Self::Shuffle => (
                "center:shuffle",
                tr("随机播放", "Shuffle"),
                IconKind::Shuffle,
                Some(s.shuffle),
            ),
            #[cfg(windows)]
            Self::Mini => (
                "center:mini",
                tr("迷你播放器", "Mini player"),
                IconKind::MiniPlayer,
                Some(crate::desktop::mini_open(cx)),
            ),
            Self::Repeat => (
                "center.repeat",
                s.repeat_label(),
                if s.repeat == RepeatMode::One {
                    IconKind::RepeatOne
                } else {
                    IconKind::Repeat
                },
                Some(s.repeat != RepeatMode::Off),
            ),
            Self::Desktop => (
                "center.desktop",
                tr("桌面歌词", "Desktop lyrics"),
                IconKind::Lyrics,
                Some(s.desktop_lyrics.is_some()),
            ),
            Self::Output => (
                "center.quality",
                tr("输出音质", "Audio output"),
                IconKind::Sliders,
                None,
            ),
        };
        let selected = toggled.unwrap_or(false);
        let ink = if selected { p.accent } else { p.text };
        let focus = s.focus.get(id, cx);
        let motion = ReliefMotion::default();
        let glyph = Icon::builtin(glyph, 17., ink)
            .relief(motion.clone(), p)
            .into_element();
        let caption = div()
            .max_w_full()
            .min_w_0()
            .text_center()
            .text_size(px(if narrow { 11.5 } else { 12. }))
            .line_height(px(16.))
            .font_weight(if selected {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::MEDIUM
            })
            .text_color(rgb(ink));
        let caption = if narrow && crate::i18n::wide() {
            caption.w_full().line_clamp(2).child(label)
        } else {
            caption.child(motion.lettering(label, ink, p))
        };
        let legend = div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(3.))
            .child(glyph)
            .child(caption);
        let button = div()
            .id(id)
            .relative()
            .min_w_0()
            .flex_1()
            .min_h(px(44.))
            .flex()
            .items_center()
            .justify_center()
            .px(px(2.))
            .py(px(3.))
            .role(Role::Button)
            .aria_label(label)
            .tab_index(0)
            .track_focus(&focus.clone().tab_stop(true))
            .cursor_pointer()
            .block_mouse_except_scroll()
            .rounded(px(9.))
            .border_1()
            .border_color(gpui::rgba(0))
            .focus_visible(move |d| d.border_color(rgb(p.focus_ring)))
            .when_some(toggled, |d, on| {
                d.aria_toggled(if on { Toggled::True } else { Toggled::False })
            })
            .when(matches!(self, Self::Search), |d| {
                d.aria_keyshortcuts("Control+K")
            })
            .relief_feedback_with_focus(
                p,
                selected,
                s.reduced,
                ReliefKind::Inscription,
                motion.clone(),
                &focus,
            )
            .on_mouse_down(MouseButton::Left, move |_, w, cx| focus.focus(w, cx))
            .on_click(cx.listener(move |s, _: &ClickEvent, w, cx| self.activate(s, w, cx)))
            .child(motion.wrap(legend));
        #[cfg(windows)]
        if matches!(self, Self::Mini) && selected {
            return button.aria_label(tr("关闭迷你", "Close mini player"));
        }
        button
    }
}

impl AppState {
    pub(super) fn center_shortcuts(
        &self,
        width: f32,
        cx: &mut Context<Self>,
    ) -> (Div, Div) {
        let p = self.center_palette();
        let row = || div().w_full().min_w_0().flex_none().flex().gap(px(4.));
        let key = |action: Action, cx: &mut Context<Self>| action.button(self, p, width < 364., cx);
        let primary = row()
            .child(key(Action::Search, cx))
            .child(key(Action::Shuffle, cx));
        #[cfg(windows)]
        let primary = if crate::desktop::mini_available(cx) {
            primary.child(key(Action::Mini, cx))
        } else {
            primary
        };
        let secondary = row()
            .child(key(Action::Repeat, cx))
            .child(key(Action::Desktop, cx))
            .child(key(Action::Output, cx));
        (primary, secondary)
    }

    pub(super) fn lyric_switches(&self, row: Div, cx: &mut Context<Self>) -> Stateful<Div> {
        let p = self.center_palette();
        let id = gpui::ElementId::Name("lyric-options".into());
        let mut group = row
            .id(id.clone())
            .role(Role::Group)
            .aria_label(tr("歌词显示", "Lyrics"))
            .flex()
            .flex_wrap()
            .items_center()
            .justify_end()
            .gap_x(px(7.))
            .gap_y(px(3.));
        let choices = [
            (tr("译文", "Translation"), self.show_translation),
            (tr("罗马音", "Romanization"), self.show_romanization),
            (tr("逐字", "By character"), self.word_reveal),
        ];
        let count = if self.lyric_style.is_writing() { 2 } else { 3 };
        for (i, (title, checked)) in choices.into_iter().take(count).enumerate() {
            // Preserve the existing group and child IDs across the change of
            // finish. Each independent toggle owns a single checkbox role.
            let key = format!("{id:?}:chip:{i}");
            let focus = self.focus.get(&key, cx);
            let check = Checkbox::new(key.into(), title, checked, &focus)
                .reduced_motion(self.reduced)
                .on_toggle(move |s: &mut Self, on, _, cx| {
                    match i {
                        0 => s.show_translation = on,
                        1 => s.show_romanization = on,
                        _ => s.word_reveal = on,
                    }
                    s.save_settings();
                    cx.notify();
                })
                .into_element(p, self.metrics(), cx)
                .h(px(29.))
                .flex_none()
                .max_w_full()
                .gap(px(5.))
                .px(px(2.))
                .text_size(px(if crate::i18n::wide() { 11.5 } else { 12.5 }));
            group = group.child(check);
        }
        group
    }
}

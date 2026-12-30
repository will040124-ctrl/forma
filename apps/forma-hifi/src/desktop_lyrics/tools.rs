//! Controls sit directly on the desktop. Hit rectangles are independent of
//! the visible lettering, the active weight, and the press displacement.
use super::{DesktopLyrics, DesktopLyricsTheme, ink, layout::RAIL};
use crate::i18n::{text as t, wide};
use forma_ui::{
    ControlFeedback as _, ControlPalette, Icon, IconKind, IconSource, ReliefKind, ReliefMotion,
    TimedTransition,
};
use gpui::{
    App, CachedPath, Context, FocusHandle, MouseButton, ScaledPixels, TransformationMatrix, Window,
    WindowControlArea, canvas, div, point, prelude::*, px, rgb, rgba,
};
use std::time::Instant;

pub(super) const UNLOCK_WIDTH: f32 = 160.;
pub(super) const UNLOCK_HEIGHT: f32 = RAIL + 2. * super::layout::EDGE;
pub(super) const KEY_COUNT: usize = Key::Close as usize + 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Key {
    Prev,
    Play,
    Next,
    Lines,
    Translation,
    Adjust,
    Pin,
    Backing,
    Lock,
    Unlock,
    Back,
    Earlier,
    Later,
    Smaller,
    Larger,
    Theme,
    Polarity,
    Close,
}
use Key::*;

const PRIMARY: &[&[Key]] = &[
    &[Prev, Play, Next],
    &[Lines, Translation, Adjust],
    &[Pin, Backing, Lock, Close],
];
const ADJUST: &[&[Key]] = &[
    &[Back],
    &[Earlier, Later],
    &[Smaller, Larger],
    &[Theme, Polarity, Close],
];
const LOCKED: &[&[Key]] = &[&[Unlock, Close]];

#[derive(Clone, Copy)]
pub(super) struct State {
    pub playing: bool,
    pub mix: f32,
    pub pending: bool,
    pub two_line: bool,
    pub translation: bool,
    pub topmost: bool,
    pub backing: bool,
    pub theme: DesktopLyricsTheme,
    pub dark_ink: bool,
    pub reduced: bool,
}

pub(super) struct Toolbar {
    pub focuses: [FocusHandle; KEY_COUNT],
    pub adjusting: bool,
    pub reveal: Reveal,
}

impl Toolbar {
    pub fn new(cx: &App) -> Self {
        Self {
            focuses: std::array::from_fn(|_| cx.focus_handle().tab_stop(true)),
            adjusting: false,
            reveal: Reveal::default(),
        }
    }
    pub fn focus(&self, key: Key) -> &FocusHandle {
        &self.focuses[key as usize]
    }
}

#[derive(Default)]
pub(super) struct Reveal {
    mix: TimedTransition,
    last: Option<Instant>,
}
impl Reveal {
    pub fn advance(&mut self, now: Instant, on: bool, instant: bool) -> (f32, bool) {
        let delta = self.last.map_or(1. / 120., |t| {
            now.saturating_duration_since(t).as_secs_f32().min(0.05)
        });
        let moving = self
            .mix
            .step(on, if on { 0.125 } else { 0.175 }, delta, instant);
        self.last = moving.then_some(now);
        (self.mix.value(), moving)
    }
}

enum Legend {
    Symbol(IconSource),
    Text(&'static str),
}

impl Key {
    fn id(self) -> &'static str {
        match self {
            Prev => "dl:prev",
            Play => "dl:play",
            Next => "dl:next",
            Lines => "dl:lines",
            Translation => "dl:trans",
            Adjust => "dl:adjust",
            Pin => "dl:top",
            Backing => "dl:backing",
            Lock => "dl:lock",
            Unlock => "dl:unlock",
            Back => "dl:back",
            Earlier => "dl:earlier",
            Later => "dl:later",
            Smaller => "dl:a-minus",
            Larger => "dl:a-plus",
            Theme => "dl:theme",
            Polarity => "dl:ink",
            Close => "desktop-lyrics:close",
        }
    }

    fn name(self, s: State) -> &'static str {
        match self {
            Prev => t("上一曲", "Previous"),
            Play if s.pending => t("取消加载", "Cancel loading"),
            Play if s.playing => t("暂停", "Pause"),
            Play => t("播放", "Play"),
            Next => t("下一曲", "Next"),
            Lines => t("双行歌词", "Two-line lyrics"),
            Translation => t("显示译文", "Show translation"),
            Adjust => t("调整歌词", "Adjust lyrics"),
            Pin => t("歌词置顶", "Keep lyrics on top"),
            Backing => t("显示歌词底板", "Show lyric panel"),
            Lock => t("启用鼠标穿透", "Enable click-through"),
            Unlock => t("解除鼠标穿透", "Disable click-through"),
            Back => t("返回播放控制", "Back to playback controls"),
            Earlier => t("歌词提前半秒", "Show lyrics half a second earlier"),
            Later => t("歌词延后半秒", "Show lyrics half a second later"),
            Smaller => t("缩小歌词", "Decrease lyric size"),
            Larger => t("放大歌词", "Increase lyric size"),
            Theme => t("切换歌词颜色", "Change lyric color"),
            Polarity if s.dark_ink => t("使用浅色歌词", "Use light lyric text"),
            Polarity => t("使用深色歌词", "Use dark lyric text"),
            Close => t("关闭桌面歌词", "Close desktop lyrics"),
        }
    }

    fn selected(self, s: State) -> Option<bool> {
        match self {
            Lines => Some(s.two_line),
            Translation => Some(s.translation),
            Pin => Some(s.topmost),
            Backing => Some(s.backing),
            _ => None,
        }
    }

    fn legend(self, s: State, compact: bool) -> Legend {
        let icon = |kind| Legend::Symbol(IconSource::builtin(kind));
        match self {
            Prev => icon(IconKind::Prev),
            Play if s.pending => icon(IconKind::Stop),
            Play => Legend::Symbol(IconSource::PlayPause(s.mix)),
            Next => icon(IconKind::Next),
            Lines => Legend::Text(t("双行", "2 lines")),
            Translation if compact && wide() => icon(IconKind::Language),
            Translation => Legend::Text(t("译文", "Trans.")),
            Adjust => icon(IconKind::Sliders),
            Pin => Legend::Text(t("置顶", "Pin")),
            Backing => icon(IconKind::Layers),
            Lock => Legend::Text(t("穿透", "Lock")),
            Unlock => Legend::Text(t("解除穿透", "Unlock")),
            Back => icon(IconKind::ChevronLeft),
            Earlier => Legend::Text("−0.5s"),
            Later => Legend::Text("+0.5s"),
            Smaller => Legend::Text("A−"),
            Larger => Legend::Text("A+"),
            Theme => Legend::Text(s.theme.name(s.dark_ink)),
            Polarity => Legend::Text(if s.dark_ink {
                t("浅色字", "Light")
            } else {
                t("深色字", "Dark")
            }),
            Close => icon(IconKind::Close),
        }
    }

    fn width(self, compact: bool, long: bool) -> f32 {
        let pair = |small, normal| if compact { small } else { normal };
        match self {
            Unlock => 96.,
            Lines | Pin | Lock | Translation if !long => pair(35., 46.),
            Lines | Pin | Lock => pair(50., 68.),
            Translation if !compact => 64.,
            Earlier | Later => {
                if long {
                    pair(48., 64.)
                } else {
                    pair(46., 54.)
                }
            }
            Smaller | Larger => {
                if long {
                    pair(36., 42.)
                } else {
                    pair(32., 36.)
                }
            }
            Polarity => {
                if long {
                    pair(54., 66.)
                } else {
                    pair(42., 64.)
                }
            }
            Theme => {
                if long {
                    pair(64., 78.)
                } else {
                    pair(40., 64.)
                }
            }
            _ => pair(26., 32.),
        }
    }
}

fn key_widths(groups: &[&[Key]], compact: bool, long: bool) -> f32 {
    groups
        .iter()
        .flat_map(|keys| keys.iter())
        .map(|key| key.width(compact, long))
        .sum()
}

// Changing pages must not move the close key or steal its neighbour's hit.
fn group_gap(groups: &[&[Key]], compact: bool, long: bool) -> f32 {
    let base = if compact { 12. } else { 25. };
    if groups != ADJUST {
        return base;
    }
    let target = key_widths(PRIMARY, compact, long) + (PRIMARY.len() - 1) as f32 * base;
    (target - key_widths(groups, compact, long)) / (groups.len() - 1) as f32
}

/// A small change in ink reflects the same interaction as key travel.
/// This remains visible on low-DPI screens where a subpixel lift rounds to 0.
pub(super) fn touched(ink: u32, dark: bool, motion: &ReliefMotion) -> u32 {
    let pose = motion.pose();
    let target = if dark { 0x00615c_u32 } else { 0xadf6e5_u32 };
    let amount = (pose.hover * 0.75 + pose.press * 0.25).clamp(0., 1.);
    let gain = if dark {
        1. - pose.press * 0.25
    } else {
        1. - pose.press * 0.18
    };
    let channel = |shift: u32| {
        let a = ((ink >> shift) & 255) as f32;
        let b = ((target >> shift) & 255) as f32;
        ((((a + (b - a) * amount) * gain).round() as u32).min(255)) << shift
    };
    channel(16) | channel(8) | channel(0)
}

fn icon(
    source: IconSource,
    motion: ReliefMotion,
    color: u32,
    dark: bool,
    size: f32,
) -> gpui::AnyElement {
    let icon = Icon::new(source, size, color);
    canvas(
        |_, _, _| (),
        move |bounds, _, w, _| {
            let color = touched(color, dark, &motion);
            let origin = bounds.center() - point(px(size * 0.5), px(size * 0.5));
            let paths = icon.vector_paths(origin);
            let scale = w.scale_factor();
            let lift = 1. - motion.pose().press;
            // Coverage follows the actual vector. There is no plate, border
            // or independent spot shadow underneath an icon.
            for path in paths.iter().flatten() {
                let mut cache = CachedPath::default();
                for (x, y, a) in [
                    (0., 1.55 * lift, 0.38),
                    (-0.9, 0., 0.42),
                    (0.9, 0., 0.42),
                    (0., -0.9, 0.42),
                    (0., 0.9, 0.48),
                    (-0.65, -0.65, 0.26),
                    (0.65, -0.65, 0.26),
                    (-0.65, 0.65, 0.28),
                    (0.65, 0.65, 0.28),
                ] {
                    let offset = point(ScaledPixels(x * scale), ScaledPixels(y * scale));
                    w.with_paint_transform(TransformationMatrix::unit().translate(offset), |w| {
                        w.paint_cached_path(
                            &mut cache,
                            rgb(if dark { 0xf8fbff } else { 0x142030 }).opacity(if dark {
                                a * 0.7
                            } else {
                                a * 0.83
                            }),
                            || Some(path.clone()),
                        );
                    });
                }
                w.paint_cached_path(&mut cache, rgb(color), || Some(path.clone()));
            }
        },
    )
    .size_full()
    .into_any_element()
}

pub(super) fn button(
    key: Key,
    focus: &FocusHandle,
    s: State,
    compact: bool,
    activate: impl Fn(&mut Window, &mut App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    let mouse_focus = focus.clone();
    let selected = key.selected(s);
    let active = selected == Some(true);
    let ink = match key {
        Theme => s.theme.colors(s.dark_ink).0,
        _ if s.dark_ink && selected == Some(false) => 0x607080,
        _ if s.dark_ink => 0x172333,
        _ if active => 0xffffff,
        _ if selected.is_some() => 0xc2cdd6,
        _ => 0xf9fafb,
    };
    let motion = ReliefMotion::default();
    let content = match key.legend(s, compact) {
        Legend::Symbol(source) => icon(
            source,
            motion.clone(),
            ink,
            s.dark_ink,
            if key == Play {
                19.
            } else if key == Close {
                15.
            } else {
                17.
            },
        ),
        Legend::Text(label) => ink::legend(
            label,
            if compact { 12. } else { 13. },
            active,
            ink,
            s.dark_ink,
            motion.clone(),
        )
        .into_any_element(),
    };
    div()
        .id(key.id())
        .role(gpui::Role::Button)
        .track_focus(focus)
        .tab_index(0)
        .aria_label(key.name(s))
        .when(key == Theme, |d| {
            d.aria_description(s.theme.name(s.dark_ink))
        })
        .when_some(selected, |d, on| {
            d.aria_toggled(if on {
                gpui::Toggled::True
            } else {
                gpui::Toggled::False
            })
        })
        .relative()
        .flex_none()
        .w(px(key.width(compact, wide())))
        .h(px(26.))
        .rounded(px(6.))
        .border_1()
        .border_color(rgba(0))
        .focus_visible(|d| d.border_color(rgb(0x83cfee)))
        .cursor_pointer()
        .relief_feedback_with_focus(
            ControlPalette::DARK,
            active,
            s.reduced,
            ReliefKind::Inscription,
            motion.clone(),
            focus,
        )
        .on_mouse_down(MouseButton::Left, move |_, w, cx| {
            mouse_focus.focus(w, cx);
            cx.stop_propagation()
        })
        .on_click(move |_, w, cx| {
            cx.stop_propagation();
            activate(w, cx);
        })
        .child(motion.wrap(div().size_full().child(content)))
}

impl DesktopLyrics {
    pub(super) fn activate(&mut self, key: Key, w: &mut Window, cx: &mut Context<Self>) {
        match key {
            Back | Adjust => {
                self.tools.adjusting = key == Adjust;
                self.tools
                    .focus(if key == Adjust { Back } else { Adjust })
                    .focus(w, cx);
                cx.notify();
                return;
            }
            Close => {
                Self::close(self.player.as_ref(), w, cx);
                return;
            }
            _ => {}
        }
        let Some(player) = &self.player else { return };
        let _ = player.update(cx, |s, cx| {
            if matches!(key, Prev | Next) {
                s.refresh_transport_snapshot();
            }
            match key {
                Prev => return s.step_playback(-1, cx),
                Next => return s.step_playback(1, cx),
                Play => return s.toggle_play_in(false, cx),
                Earlier => return s.change_lyric_offset(Some(-500), cx),
                Later => return s.change_lyric_offset(Some(500), cx),
                Lock | Unlock => return s.set_desktop_lyrics_locked(key == Lock, cx),
                Smaller | Larger => {
                    let step = if key == Larger { 1. } else { -1. };
                    s.desktop_lyrics_font_scale =
                        ((s.desktop_lyrics_font_scale * 10.).round() + step).clamp(7., 15.) / 10.;
                }
                Polarity => s.desktop_lyrics_dark_ink = !s.desktop_lyrics_dark_ink,
                Theme => s.desktop_lyrics_theme = s.desktop_lyrics_theme.next(),
                Lines => s.desktop_lyrics_two_line = !s.desktop_lyrics_two_line,
                Translation => s.show_translation = !s.show_translation,
                Pin => s.desktop_lyrics_topmost = !s.desktop_lyrics_topmost,
                Backing => s.desktop_lyrics_backing = !s.desktop_lyrics_backing,
                Back | Adjust | Close => return,
            }
            s.save_settings();
            cx.notify();
        });
    }

    pub(super) fn titlebar(
        &self,
        state: State,
        locked: bool,
        alpha: f32,
        width: f32,
        cx: &Context<Self>,
    ) -> gpui::Div {
        let rail = div()
            .w_full()
            .h(px(RAIL))
            .flex_none()
            .flex()
            .items_center()
            .justify_center();
        if alpha <= 0. {
            return rail.when(!locked, |d| d.window_control_area(WindowControlArea::Drag));
        }
        let compact = width < 540.;
        let groups = if locked {
            LOCKED
        } else if self.tools.adjusting {
            ADJUST
        } else {
            PRIMARY
        };
        let side = || {
            div()
                .flex_1()
                .h_full()
                .when(!locked, |d| d.window_control_area(WindowControlArea::Drag))
        };
        let mut rail = rail.opacity(alpha).child(side());
        for (i, group) in groups.iter().enumerate() {
            if i > 0 {
                rail = rail.child(
                    div()
                        .flex_none()
                        .w(px(group_gap(groups, compact, wide())))
                        .h_full()
                        .window_control_area(WindowControlArea::Drag),
                );
            }
            for &key in *group {
                let view = cx.weak_entity();
                rail = rail.child(button(
                    key,
                    self.tools.focus(key),
                    state,
                    compact,
                    move |w, cx| {
                        let _ = view.update(cx, |view, cx| view.activate(key, w, cx));
                    },
                ));
            }
        }
        rail.child(side())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn no_desktop_action_drops_out_at_minimum_width() {
        let mut visited = [0; KEY_COUNT];
        for groups in [PRIMARY, ADJUST, LOCKED] {
            for &key in groups.iter().flat_map(|g| g.iter()) {
                visited[key as usize] += 1;
            }
            for long in [true, false] {
                for (compact, room) in [(true, super::super::MIN_WIDTH), (false, 540.)] {
                    let gap = group_gap(groups, compact, long);
                    assert!(gap >= 6.);
                    let width = key_widths(groups, compact, long) + (groups.len() - 1) as f32 * gap;
                    if groups == ADJUST {
                        assert_eq!(
                            width,
                            key_widths(PRIMARY, compact, long)
                                + 2. * group_gap(PRIMARY, compact, long)
                        );
                    }
                    assert!(width <= room - 16.);
                    if groups == LOCKED {
                        assert!(width <= UNLOCK_WIDTH);
                    }
                }
            }
        }
        assert!(visited.iter().all(|&count| count != 0));
    }

    #[test]
    fn revealing_tools_reverses_without_jump_and_sleeps_at_rest() {
        let mut r = Reveal::default();
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        assert_eq!(r.advance(start, false, false), (0., false));
        assert!(r.advance(at(10), true, false).1);
        let (value, _) = r.advance(at(60), true, false);
        assert!(value > 0. && value < 1.);
        assert_eq!(r.advance(at(60), false, false).0, value);
        for ms in (70..=410).step_by(10) {
            r.advance(at(ms), false, false);
        }
        assert_eq!(r.advance(at(420), false, false), (0., false));
        assert_eq!(r.advance(at(430), true, true), (1., false));
        assert_eq!(r.advance(at(440), false, true), (0., false));
    }
}

#[cfg(test)]
pub(super) fn check_native_labels(w: &Window) {
    use crate::i18n::{Language, current};
    let language = current();
    for lang in Language::ALL {
        lang.apply();
        for dark_ink in [false, true] {
            for theme in DesktopLyricsTheme::ALL {
                let s = State {
                    playing: false,
                    mix: 0.,
                    pending: false,
                    two_line: true,
                    translation: true,
                    topmost: true,
                    backing: true,
                    dark_ink,
                    theme,
                    reduced: true,
                };
                for compact in [false, true] {
                    for &key in [PRIMARY, ADJUST, LOCKED]
                        .into_iter()
                        .flatten()
                        .flat_map(|g| g.iter())
                    {
                        if let Legend::Text(label) = key.legend(s, compact) {
                            let width = key.width(compact, wide()) - 2.;
                            let weight = if key.selected(s) == Some(true) {
                                gpui::FontWeight::BOLD
                            } else {
                                gpui::FontWeight::SEMIBOLD
                            };
                            let line = ink::shape(
                                label.into(),
                                if compact { 12. } else { 13. },
                                weight,
                                w,
                            );
                            assert!(
                                line.width <= px(width),
                                "{lang:?} {key:?} '{label}' = {:?} vs {width}",
                                line.width
                            );
                        }
                    }
                }
            }
        }
    }
    language.apply();
}

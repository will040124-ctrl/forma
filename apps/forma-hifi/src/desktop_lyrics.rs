//! Floating, click-through desktop captions. The lettering and the tools
//! share one baseline grid independent of the player window.
#[cfg(any(test, debug_assertions))]
mod capture;
mod ink;
mod layout;
mod tools;
#[cfg(debug_assertions)]
pub(crate) use capture::run_capture_mode;

use forma_ui::TimedTransition;
use gpui::{
    App, Bounds, Context, FocusHandle, Pixels, Render, Subscription, TitlebarOptions, WeakEntity,
    Window, WindowBackgroundAppearance, WindowBounds, WindowControlArea, WindowKind, WindowOptions,
    div, point, prelude::*, px, rgba, size,
};
use std::{
    io::Write,
    path::PathBuf,
    time::{Duration, Instant},
};

use crate::state::AppState;

const CORNER_RADIUS: f32 = 12.0;
const DEFAULT_WIDTH: f32 = 780.0;
const DEFAULT_HEIGHT: f32 = 152.0;
const MIN_WIDTH: f32 = 380.0;
const MIN_HEIGHT: f32 = 96.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DesktopLyricsTheme {
    #[default]
    ClassicWhite,
    NetEaseRed,
    SkyBlue,
    WarmGold,
    MintGreen,
}

impl DesktopLyricsTheme {
    pub const ALL: [Self; 5] = [
        Self::ClassicWhite,
        Self::NetEaseRed,
        Self::SkyBlue,
        Self::WarmGold,
        Self::MintGreen,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::ClassicWhite => "white",
            Self::NetEaseRed => "red",
            Self::SkyBlue => "blue",
            Self::WarmGold => "gold",
            Self::MintGreen => "mint",
        }
    }

    pub fn from_id(id: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|theme| theme.id() == id)
            .unwrap_or_default()
    }

    pub fn next(self) -> Self {
        let idx = Self::ALL
            .iter()
            .position(|&theme| theme == self)
            .unwrap_or(0);
        Self::ALL[(idx + 1) % Self::ALL.len()]
    }

    fn name(self, dark_ink: bool) -> &'static str {
        if dark_ink {
            return match self {
                Self::ClassicWhite => crate::i18n::text("水墨", "Ink"),
                Self::NetEaseRed => crate::i18n::text("胭脂", "Berry"),
                Self::SkyBlue => crate::i18n::text("湖蓝", "Lake"),
                Self::WarmGold => crate::i18n::text("琥珀", "Amber"),
                Self::MintGreen => crate::i18n::text("松绿", "Pine"),
            };
        }
        match self {
            Self::ClassicWhite => crate::i18n::text("纯白", "White"),
            Self::NetEaseRed => crate::i18n::text("云红", "Rose"),
            Self::SkyBlue => crate::i18n::text("晴蓝", "Sky"),
            Self::WarmGold => crate::i18n::text("暖金", "Gold"),
            Self::MintGreen => crate::i18n::text("薄荷", "Mint"),
        }
    }

    /// Returns `(sung_hex, waiting_hex, outline_hex)`.
    pub fn colors(self, dark_ink: bool) -> (u32, u32, u32) {
        if dark_ink {
            let sung = match self {
                Self::ClassicWhite => 0x142334,
                Self::NetEaseRed => 0x9e3048,
                Self::SkyBlue => 0x115f89,
                Self::WarmGold => 0x825219,
                Self::MintGreen => 0x13695e,
            };
            return (sung, 0x526377, 0xf6fbff);
        }
        match self {
            Self::ClassicWhite => (0xffffff, 0xb4c5d3, 0x0d1117),
            Self::NetEaseRed => (0xff9094, 0xe8eff2, 0x16090c),
            Self::SkyBlue => (0x8adeff, 0xdeecf4, 0x09131c),
            Self::WarmGold => (0xffdf98, 0xeee8da, 0x171208),
            Self::MintGreen => (0x96edc8, 0xddeee7, 0x091712),
        }
    }
}

/// The floating window can stay visible while the main player is minimized.
/// Start a stroke only when both states were visible in this toolbar.
#[derive(Default)]
struct PlayGlyph {
    mix: TimedTransition,
    frame: Option<Instant>,
    visible: bool,
}

impl PlayGlyph {
    fn advance(&mut self, now: Instant, playing: bool, visible: bool, reduced: bool) -> bool {
        let dt = self.frame.map_or(1. / 120., |previous| {
            now.saturating_duration_since(previous)
                .as_secs_f32()
                .min(0.05)
        });
        let instant = reduced || !visible || !self.visible;
        self.visible = visible;
        let moving = self.mix.step(playing, 0.18, dt, instant);
        self.frame = moving.then_some(now);
        moving
    }
}

#[derive(Clone, Debug, PartialEq)]
struct SavedGeometry {
    display: String,
    x_frac: f32,
    y_frac: f32,
    width: Option<f32>,
    height: Option<f32>,
}

fn parse_saved_geometry(text: &str) -> Option<SavedGeometry> {
    let mut fields = text.split_whitespace();
    let display = fields.next()?.to_owned();
    let x_frac = fields.next()?.parse::<f32>().ok()?;
    let y_frac = fields.next()?.parse::<f32>().ok()?;
    if !(0.0..=1.0).contains(&x_frac) || !(0.0..=1.0).contains(&y_frac) {
        return None;
    }
    let width = fields
        .next()
        .and_then(|v| v.parse::<f32>().ok())
        .filter(|w| w.is_finite() && *w >= MIN_WIDTH);
    let height = fields
        .next()
        .and_then(|v| v.parse::<f32>().ok())
        .filter(|h| h.is_finite() && *h >= MIN_HEIGHT);
    Some(SavedGeometry {
        display,
        x_frac,
        y_frac,
        width,
        height,
    })
}

pub(crate) struct DesktopLyrics {
    player: Option<WeakEntity<AppState>>,
    focus: FocusHandle,
    tools: tools::Toolbar,
    ink: ink::Ink,
    play_glyph: PlayGlyph,
    wake: Option<(Instant, gpui::Task<()>)>,
    last_bounds: Option<Bounds<Pixels>>,
    persist_task: Option<gpui::Task<()>>,
    snapshot: Option<forma_audio::Snapshot>,
    _player_updates: Option<Subscription>,
    locked_hover: bool,
    lock_poll: Option<gpui::Task<()>>,
    #[cfg(target_os = "windows")]
    frame: Option<(gpui::Size<Pixels>, f32, bool, bool, bool)>,
    #[cfg(any(test, debug_assertions))]
    preview: Option<capture::Preview>,
}

impl DesktopLyrics {
    fn new(
        player: Option<&gpui::Entity<AppState>>,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        // This is GPUI's local focus. The popup still opens without taking
        // desktop activation from the application the listener is using.
        focus.focus(window, cx);
        cx.on_focus_lost(window, |this, w, cx| this.focus.focus(w, cx))
            .detach();
        Self {
            player: player.map(|p| p.downgrade()),
            focus,
            tools: tools::Toolbar::new(cx),
            ink: ink::Ink::default(),
            play_glyph: PlayGlyph::default(),
            wake: None,
            last_bounds: Some(bounds),
            persist_task: None,
            snapshot: None,
            _player_updates: player.map(|p| cx.observe(p, |_, _, cx| cx.notify())),
            locked_hover: false,
            lock_poll: None,
            #[cfg(target_os = "windows")]
            frame: None,
            #[cfg(any(test, debug_assertions))]
            preview: None,
        }
    }

    fn close(player: Option<&WeakEntity<AppState>>, window: &mut Window, cx: &mut App) {
        if let Some(player) = player {
            let _ = player.update(cx, |state, cx| {
                state.desktop_lyrics_locked = false;
                state.desktop_lyrics = None;
                cx.notify();
            });
        }
        remember_position(window, cx);
        window.remove_window();
    }

    fn handle_key(&mut self, event: &gpui::KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        let mods = key.modifiers;
        if w.default_prevented() || mods.alt || mods.platform {
            return;
        }
        match key.key.as_str() {
            "tab" if !mods.control => {
                if mods.shift {
                    w.focus_prev(cx);
                } else {
                    w.focus_next(cx);
                }
            }
            "escape" if !mods.control && !mods.shift => {
                if !event.is_held {
                    if self.tools.adjusting {
                        self.activate(tools::Key::Back, w, cx);
                    } else {
                        Self::close(self.player.as_ref(), w, cx);
                    }
                }
            }
            "l" | "L" if mods.control && mods.shift => {
                if !event.is_held
                    && let Some(player) = &self.player
                {
                    let _ = player.update(cx, |s, cx| {
                        s.set_desktop_lyrics_locked(!s.desktop_lyrics_locked, cx);
                    });
                }
            }
            _ => return,
        }
        w.prevent_default();
        cx.stop_propagation();
    }

    fn schedule_redraw(&mut self, delay: Option<f64>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(delay) = delay else {
            self.wake = None;
            return;
        };
        if delay <= 0.020 {
            self.wake = None;
            window.request_animation_frame();
            return;
        }
        let now = Instant::now();
        let delay = Duration::from_secs_f64(delay.min(10.0));
        let deadline = now + delay;
        if self
            .wake
            .as_ref()
            .is_some_and(|(existing, _)| *existing > now && *existing <= deadline)
        {
            return;
        }
        let task = cx.spawn(async move |weak, cx| {
            cx.background_executor().timer(delay).await;
            let _ = weak.update(cx, |_, cx| cx.notify());
        });
        self.wake = Some((deadline, task));
    }

    fn schedule_persist(&mut self, window: &Window, cx: &mut Context<Self>) {
        let bounds = window.bounds();
        if self.last_bounds == Some(bounds) {
            return;
        }
        self.last_bounds = Some(bounds);
        self.persist_task = Some(cx.spawn_in(window, async move |_, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(450))
                .await;
            let _ = cx.update(|window, cx| remember_position(window, cx));
        }));
    }

    fn sync_lock_poll(&mut self, locked: bool, window: &Window, cx: &mut Context<Self>) {
        if !locked {
            self.lock_poll = None;
            self.locked_hover = false;
            return;
        }
        #[cfg(not(target_os = "windows"))]
        let _ = window;
        #[cfg(target_os = "windows")]
        if self.lock_poll.is_none() {
            self.lock_poll = Some(cx.spawn_in(window, async move |weak, cx| {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(100))
                        .await;
                    let alive = cx.update(|window, cx| {
                        let hovered = crate::window_chrome::cursor_in_top_center(
                            window,
                            tools::UNLOCK_WIDTH,
                            tools::UNLOCK_HEIGHT,
                        );
                        weak.update(cx, |view, cx| {
                            if view.locked_hover != hovered {
                                view.locked_hover = hovered;
                                cx.notify();
                            }
                        })
                        .is_ok()
                    });
                    if !alive.unwrap_or(false) {
                        break;
                    }
                }
            }));
        }
    }
}

fn position_file() -> Option<PathBuf> {
    Some(crate::state::app_profile_dir()?.join("desktop-lyrics-position.txt"))
}

fn saved_position() -> Option<SavedGeometry> {
    let text = std::fs::read_to_string(position_file()?).ok()?;
    parse_saved_geometry(&text)
}

pub(crate) fn remember_position(window: &Window, cx: &App) {
    let (Some(display), Some(path)) = (window.display(cx), position_file()) else {
        return;
    };
    let Ok(id) = display.uuid() else {
        return;
    };
    let area = display.visible_bounds();
    let bounds = window.bounds();
    let fraction = |offset: Pixels, available: Pixels| {
        (f32::from(offset) / f32::from(available).max(1.0)).clamp(0.0, 1.0)
    };
    let x = fraction(
        bounds.origin.x - area.origin.x,
        area.size.width - bounds.size.width,
    );
    let y = fraction(
        bounds.origin.y - area.origin.y,
        area.size.height - bounds.size.height,
    );
    let w = f32::from(bounds.size.width).max(MIN_WIDTH);
    let h = f32::from(bounds.size.height).max(MIN_HEIGHT);
    let Some(directory) = path.parent() else {
        return;
    };
    if std::fs::create_dir_all(directory).is_ok()
        && let Ok(mut temporary) = tempfile::NamedTempFile::new_in(directory)
        && writeln!(temporary, "{id} {x:.5} {y:.5} {w:.1} {h:.1}").is_ok()
    {
        let _ = temporary.persist(path);
    }
}

impl AppState {
    pub(crate) fn set_desktop_lyrics_locked(&mut self, locked: bool, cx: &mut Context<Self>) {
        if self.desktop_lyrics.is_none() || self.desktop_lyrics_locked == locked {
            return;
        }
        self.desktop_lyrics_locked = locked;
        let accent = self.palette().accent;
        if locked {
            self.show_toast(crate::i18n::text("桌面歌词已开启鼠标穿透（悬停顶中 / Ctrl+Shift+L 可解锁）", "Desktop lyrics ignore clicks. Hover at the top or press Ctrl+Shift+L to unlock."), accent, cx);
        } else {
            self.show_toast(
                crate::i18n::text("桌面歌词已取消鼠标穿透", "Desktop lyrics are unlocked"),
                accent,
                cx,
            );
        }
        cx.notify();
    }

    pub(crate) fn toggle_desktop_lyrics(&mut self, window: &Window, cx: &mut Context<Self>) {
        if let Some(handle) = self.desktop_lyrics.take() {
            self.desktop_lyrics_locked = false;
            let _ = handle.update(cx, |_, window, cx| {
                remember_position(window, cx);
                window.remove_window();
            });
            cx.notify();
            return;
        }

        let saved = saved_position().and_then(|geom| {
            let display = cx.displays().into_iter().find(|display| {
                display
                    .uuid()
                    .is_ok_and(|uuid| uuid.to_string() == geom.display)
            })?;
            Some((display, geom))
        });
        let Some(display) = saved
            .as_ref()
            .map(|(display, _)| display.clone())
            .or_else(|| window.display(cx))
            .or_else(|| cx.primary_display())
        else {
            return;
        };
        let work_area = display.visible_bounds();
        let saved_geom = saved.as_ref().map(|(_, g)| g);
        let width = saved_geom
            .and_then(|g| g.width)
            .unwrap_or(DEFAULT_WIDTH)
            .clamp(
                MIN_WIDTH.min(f32::from(work_area.size.width)),
                f32::from(work_area.size.width),
            );
        let height = saved_geom
            .and_then(|g| g.height)
            .unwrap_or(DEFAULT_HEIGHT)
            .clamp(
                MIN_HEIGHT.min(f32::from(work_area.size.height)),
                f32::from(work_area.size.height),
            );
        let width = px(width);
        let height = px(height);
        let horizontal = (work_area.size.width - width).max(px(0.0));
        let vertical = (work_area.size.height - height).max(px(0.0));
        let (x, y) = if let Some(geom) = saved_geom {
            (horizontal * geom.x_frac, vertical * geom.y_frac)
        } else {
            (horizontal * 0.5, vertical - vertical.min(px(42.0)))
        };
        let bounds = Bounds {
            origin: point(work_area.origin.x + x, work_area.origin.y + y),
            size: size(width, height),
        };
        let options = WindowOptions {
            titlebar: Some(TitlebarOptions {
                title: Some(crate::i18n::text("forma 桌面歌词", "Forma Desktop Lyrics").into()),
                appears_transparent: true,
                ..Default::default()
            }),
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(MIN_WIDTH), px(MIN_HEIGHT))),
            display_id: Some(display.id()),
            kind: WindowKind::PopUp,
            focus: false,
            is_resizable: true,
            is_minimizable: false,
            window_background: WindowBackgroundAppearance::Transparent,
            ..Default::default()
        };

        // GPUI draws the first frame inside open_window. Release the player entity
        // before that frame reads it.
        let player = cx.weak_entity();
        cx.defer(move |cx| {
            let Some(entity) = player.upgrade() else {
                return;
            };
            if entity.read(cx).desktop_lyrics.is_some() {
                return;
            }
            let opened = cx.open_window(options, |window, cx| {
                window.on_window_should_close(cx, |window, cx| {
                    remember_position(window, cx);
                    true
                });
                cx.new(|cx| DesktopLyrics::new(Some(&entity), bounds, window, cx))
            });
            entity.update(cx, |state, cx| {
                match opened {
                    Ok(handle) => {
                        state.desktop_lyrics = Some(handle);
                        state.desktop_lyrics_locked = false;
                        state.desktop_lyrics_error = false;
                        if state.lyric.is_none() {
                            state.request_lyrics(cx);
                        }
                    }
                    Err(error) => {
                        eprintln!("Unable to open desktop lyrics: {error:#}");
                        state.desktop_lyrics_error = true;
                    }
                }
                cx.notify();
            });
        });
    }
}

/// Both the native player and the deterministic preview use this presentation.
/// There is only one caption layout and one control tree.
struct Presentation<'a> {
    stage: Option<(&'a crate::lyrics_page::LyricStage, f64)>,
    placeholder: &'static str,
    tools: tools::State,
    locked: bool,
    scale: f32,
    reveal_words: bool,
    romanization: bool,
    advancing: bool,
    buffering: bool,
    seeking: bool,
}

impl<'a> Presentation<'a> {
    fn read(
        state: Option<&'a AppState>,
        snapshot: &mut Option<forma_audio::Snapshot>,
        reduced: bool,
    ) -> Self {
        use crate::i18n::text as t;
        let mut result = Self {
            stage: None,
            placeholder: t("播放一首歌后显示歌词", "Play a song to see lyrics"),
            tools: tools::State {
                playing: false,
                pending: false,
                mix: 0.,
                two_line: true,
                translation: true,
                topmost: true,
                backing: false,
                dark_ink: false,
                theme: DesktopLyricsTheme::ClassicWhite,
                reduced,
            },
            locked: false,
            scale: 1.,
            reveal_words: false,
            romanization: false,
            advancing: false,
            buffering: false,
            seeking: false,
        };
        let Some(s) = state else { return result };
        let pending = s.pending_online.is_some();
        // The owner may be minimized or in the tray. Use one live transport
        // sample for both the button and the lyric clock, even without text.
        let snap = match snapshot {
            Some(snap) => {
                s.engine.update_snapshot(snap);
                snap
            }
            None => snapshot.insert(s.engine.snapshot()),
        };
        result.tools = tools::State {
            playing: snap.playing,
            pending,
            mix: 0.,
            two_line: s.desktop_lyrics_two_line,
            translation: s.show_translation,
            topmost: s.desktop_lyrics_topmost,
            backing: s.desktop_lyrics_backing,
            dark_ink: s.desktop_lyrics_dark_ink,
            theme: s.desktop_lyrics_theme,
            reduced: reduced || s.reduced,
        };
        result.locked = s.desktop_lyrics_locked;
        result.scale = s.desktop_lyrics_font_scale;
        result.romanization = s.show_romanization;
        result.reveal_words = s.word_reveal;
        if pending || s.now_online.is_some() || s.current_track().is_some() {
            result.placeholder = if pending {
                t("正在加载歌曲…", "Loading track…")
            } else if s.lyrics_pending {
                t("正在获取歌词…", "Loading lyrics…")
            } else {
                t("暂无歌词", "No lyrics available")
            };
        }
        if let Some(stage) = s.lyric.as_ref().filter(|_| !pending) {
            if s.snapshot_matches_track(snap) {
                result.stage = Some((stage, s.lyric_time_at(snap)));
                result.advancing = snap.playing;
                result.buffering = snap.stream_waiting && snap.buffered <= 0.04;
            } else {
                result.placeholder = t("等待播放…", "Waiting for playback…");
            }
            result.seeking = s.lyric_seek_pending(snap);
        }
        result
    }
}

impl Render for DesktopLyrics {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let player = self.player.as_ref().and_then(|p| p.upgrade());
        let view = Presentation::read(
            player.as_ref().map(|p| p.read(cx)),
            &mut self.snapshot,
            cx.reduce_motion(),
        );
        #[cfg(any(debug_assertions, test))]
        let mut view = view;
        #[cfg(any(debug_assertions, test))]
        let preview = self.preview.as_ref();
        #[cfg(any(debug_assertions, test))]
        if let Some(p) = preview {
            view.stage = Some((&p.stage, p.time));
            view.tools = tools::State {
                playing: p.playing,
                pending: false,
                mix: 0.,
                two_line: p.two_line,
                translation: p.show_translation,
                topmost: p.topmost,
                backing: p.backing,
                dark_ink: p.dark_ink,
                theme: p.theme,
                reduced: p.reduced,
            };
            view.scale = p.font_scale;
            view.locked = p.locked;
            view.reveal_words = true;
            view.romanization = true;
        }
        #[cfg(any(debug_assertions, test))]
        let capture = preview.is_some();
        #[cfg(not(any(debug_assertions, test)))]
        let capture = false;

        let locked = view.locked;
        let mut state = view.tools;
        let size = window.viewport_size();
        let keyboard = !capture && window.is_window_active() && window.last_input_was_keyboard();
        let hovered = if locked {
            self.locked_hover
        } else {
            window.is_window_hovered()
        };
        #[cfg(any(debug_assertions, test))]
        let hovered = preview.map_or(hovered, |p| p.show_controls);
        let visible = hovered || keyboard;
        let now = Instant::now();
        #[cfg(any(debug_assertions, test))]
        let now = preview.and_then(|p| p.clock).unwrap_or(now);
        let snap = state.reduced || keyboard || locked || !window.is_visible();
        #[cfg(any(debug_assertions, test))]
        let snap = preview.map_or(snap, |p| p.clock.is_none() || p.reduced || locked);
        let (alpha, changing) = self.tools.reveal.advance(now, visible, snap);
        if locked || (alpha <= 0. && !visible) {
            self.tools.adjusting = false;
        }
        let morph = self.play_glyph.advance(
            now,
            state.playing,
            !locked && visible && !state.pending && (window.is_visible() || capture),
            state.reduced,
        );
        state.mix = self.play_glyph.mix.value();

        let options = ink::Options {
            scale: view.scale,
            two_line: state.two_line,
            reveal: view.reveal_words && !state.reduced,
            translation: state.translation,
            romanization: view.romanization,
            colors: state.theme.colors(state.dark_ink),
            dark_ink: state.dark_ink,
            backing: state.backing,
        };
        let (body, next) = self.ink.body(view.stage, options, view.placeholder, window);
        let redraw = if view.seeking {
            Some(0.045)
        } else if view.advancing {
            view.stage.zip(next).map(|((_, time), when)| {
                if view.buffering {
                    0.12
                } else {
                    (when - time).max(0.)
                }
            })
        } else {
            None
        };
        if !capture {
            self.schedule_persist(window, cx);
            self.sync_lock_poll(locked, window, cx);
            self.schedule_redraw(redraw, window, cx);
            if changing || morph {
                window.request_animation_frame();
            }
        }

        #[cfg(target_os = "windows")]
        if !capture {
            // Keyboard access never steals a pointer from the application below.
            let click_through = locked && !self.locked_hover;
            let frame = (
                size,
                window.scale_factor(),
                state.backing,
                click_through,
                state.topmost,
            );
            if self.frame != Some(frame) {
                self.frame = Some(frame);
                window.defer(cx, move |window, _| {
                    crate::window_chrome::lyrics_frame(
                        window,
                        state.backing.then_some(CORNER_RADIUS),
                        click_through,
                        state.topmost,
                    );
                });
            }
        }

        div()
            .size_full()
            .relative()
            .overflow_hidden()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::handle_key))
            .when(state.backing, |root| {
                root.rounded(px(CORNER_RADIUS)).bg(rgba(if state.dark_ink {
                    0xf3f7fdad
                } else {
                    0x111b298c
                }))
            })
            .py(px(layout::EDGE))
            .flex()
            .flex_col()
            .child(self.titlebar(state, locked, alpha, size.width.into(), cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .when(!locked, |row| {
                        row.window_control_area(WindowControlArea::Drag)
                    })
                    .child(body),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{DesktopLyricsTheme, SavedGeometry, parse_saved_geometry};

    #[test]
    fn desktop_play_glyph_reverses_and_stops_when_hidden_or_reduced() {
        use std::time::{Duration, Instant};

        let mut glyph = super::PlayGlyph::default();
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        assert!(!glyph.advance(at(0), true, true, false));
        assert_eq!(glyph.mix.value(), 1.);
        assert!(glyph.advance(at(25), false, true, false));
        assert!(glyph.advance(at(70), false, true, false));
        let partial = glyph.mix.value();
        assert!(partial > 0. && partial < 1.);
        assert!(glyph.advance(at(70), true, true, false));
        assert_eq!(glyph.mix.value(), partial);
        for ms in (90..=390).step_by(20) {
            glyph.advance(at(ms), true, true, false);
        }
        assert_eq!(glyph.mix.value(), 1.);
        assert!(glyph.frame.is_none());
        assert!(glyph.advance(at(410), false, true, false));
        assert!(!glyph.advance(at(420), false, false, false));
        assert_eq!(glyph.mix.value(), 0.);
        assert!(!glyph.advance(at(450), true, true, false));
        assert!(!glyph.advance(at(460), false, true, true));
        assert_eq!(glyph.mix.value(), 0.);
        assert!(glyph.frame.is_none());
    }

    #[gpui::test]
    fn lyric_toolbar_keeps_hits_fixed_and_dragging_to_a_neighbour_cancels(
        cx: &mut gpui::TestAppContext,
    ) {
        use super::tools::{Key, State, button};
        use gpui::{Bounds, Context, MouseButton, Pixels, Window, div, prelude::*, px};
        use std::{cell::Cell, rc::Rc};

        struct Tools {
            hits: Rc<Cell<[usize; 2]>>,
            bounds: Rc<Cell<[Bounds<Pixels>; 2]>>,
            compact: bool,
            focus: [gpui::FocusHandle; 2],
        }
        impl Render for Tools {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let mut state = State {
                    playing: true,
                    pending: false,
                    mix: 1.,
                    two_line: false,
                    translation: false,
                    topmost: true,
                    backing: false,
                    dark_ink: false,
                    theme: DesktopLyricsTheme::WarmGold,
                    reduced: true,
                };
                let bounds = self.bounds.clone();
                let mut row = div().flex().items_start().gap(px(2.));
                for (i, key) in [Key::Lines, Key::Translation].into_iter().enumerate() {
                    let hits = self.hits.clone();
                    let active = hits.get()[i] % 2 == 1;
                    state.translation = active;
                    state.two_line = active;
                    row = row.child(button(
                        key,
                        &self.focus[i],
                        state,
                        self.compact,
                        move |w, _| {
                            let mut counts = hits.get();
                            counts[i] += 1;
                            hits.set(counts);
                            w.refresh();
                        },
                    ));
                }
                row.on_children_prepainted(move |b, _, _| bounds.set([b[0], b[1]]))
            }
        }

        for compact in [false, true] {
            let hits = Rc::new(Cell::new([0; 2]));
            let bounds = Rc::new(Cell::new([Bounds::default(); 2]));
            let (_, window) = cx.add_window_view(|_, cx| Tools {
                focus: std::array::from_fn(|_| cx.focus_handle()),
                hits: hits.clone(),
                bounds: bounds.clone(),
                compact,
            });
            let original = bounds.get();
            assert!(
                original
                    .iter()
                    .all(|b| b.size.height >= px(24.) && b.size.width >= px(24.))
            );
            let [first, second] = original.map(|b| b.center());
            let left = MouseButton::Left;
            window.simulate_mouse_down(first, left, Default::default());
            window.simulate_mouse_move(second, left, Default::default());
            window.simulate_mouse_up(second, left, Default::default());
            assert_eq!(hits.get(), [0, 0]);
            for (point, expected) in [(first, [1, 0]), (second, [1, 1]), (first, [2, 1])] {
                window.simulate_click(point, Default::default());
                assert_eq!(hits.get(), expected);
                assert_eq!(bounds.get(), original);
            }
        }
    }

    #[gpui::test]
    fn desktop_transport_does_not_reuse_a_hidden_players_last_frame(cx: &mut gpui::TestAppContext) {
        use super::{AppState, DesktopLyrics, Presentation};
        use gpui::{AppContext, px, size};
        let dir = tempfile::tempdir().unwrap();
        let player = cx.new(|cx| AppState::new(cx, dir.path().to_owned()));
        let win = cx.open_window(
            size(px(super::DEFAULT_WIDTH), px(super::DEFAULT_HEIGHT)),
            |w, cx| DesktopLyrics::new(Some(&player), w.bounds(), w, cx),
        );
        player.update(cx, |s, _| {
            s.scan_rx = None;
            assert!(!s.engine.snapshot().playing);
            // While minimized, the main window can keep an old play state
            // even after the engine has stopped. This also affects songs
            // without lyrics because the transport must still be usable.
            s.snap.playing = true;
            let view = Presentation::read(Some(s), &mut None, false);
            assert!(!view.tools.playing);
        });
        win.update(cx, |view, w, cx| {
            view.activate(super::tools::Key::Play, w, cx)
        })
        .unwrap();
        player.update(cx, |s, _| assert!(!s.snap.playing));
    }

    #[gpui::test]
    fn desktop_keyboard_lyrics(cx: &mut gpui::TestAppContext) {
        check_toolbar(cx, super::DEFAULT_WIDTH, super::DEFAULT_HEIGHT);
    }

    #[gpui::test]
    fn desktop_keyboard_lyrics_compact(cx: &mut gpui::TestAppContext) {
        check_toolbar(cx, super::MIN_WIDTH, super::MIN_HEIGHT);
    }

    fn check_toolbar(cx: &mut gpui::TestAppContext, width: f32, height: f32) {
        use super::{AppState, DesktopLyrics};
        use gpui::{AppContext, InputEvent, KeyUpEvent, Keystroke, px, size};
        let dir = tempfile::tempdir().unwrap();
        assert!(super::position_file().is_none());
        let player = cx.new(|cx| AppState::new(cx, dir.path().to_owned()));
        player.update(cx, |s, _| {
            s.scan_rx = None;
            s.output_list_loading = true;
            s.reduced = true;
        });
        let win = cx.open_window(size(px(width), px(height)), |w, cx| {
            DesktopLyrics::new(Some(&player), w.bounds(), w, cx)
        });
        let any: gpui::AnyWindowHandle = win.into();
        player.update(cx, |s, _| s.desktop_lyrics = Some(win));
        any.update(cx, |_, w, _| w.activate_window()).unwrap();
        cx.run_until_parked();
        let press = |cx: &mut gpui::TestAppContext, key: &'static str| {
            cx.simulate_keystrokes(any, key);
            any.update(cx, |_, w, cx| {
                let up = KeyUpEvent {
                    keystroke: Keystroke::parse(key).unwrap(),
                };
                w.dispatch_event(up.to_platform_input(), cx);
            })
            .unwrap();
            cx.run_until_parked();
        };
        press(cx, "tab");
        win.update(cx, |view, w, _| {
            assert!(view.tools.focus(super::tools::Key::Prev).is_focused(w))
        })
        .unwrap();
        press(cx, "tab");
        win.update(cx, |view, w, _| {
            assert!(view.tools.focus(super::tools::Key::Play).is_focused(w))
        })
        .unwrap();
        press(cx, "tab");
        win.update(cx, |view, w, _| {
            assert!(view.tools.focus(super::tools::Key::Next).is_focused(w))
        })
        .unwrap();
        press(cx, "shift-tab");
        press(cx, "shift-tab");
        win.update(cx, |view, w, _| {
            assert!(view.tools.focus(super::tools::Key::Prev).is_focused(w))
        })
        .unwrap();
        press(cx, "shift-tab");
        win.update(cx, |view, w, _| {
            assert!(view.tools.focus(super::tools::Key::Close).is_focused(w))
        })
        .unwrap();
        let backing = player.update(cx, |s, _| s.desktop_lyrics_backing);
        for key in ["shift-tab", "shift-tab", "space"] {
            press(cx, key);
        }
        player.update(cx, |s, _| {
            assert_ne!(s.desktop_lyrics_backing, backing);
            assert!(!s.snap.playing && !s.desktop_lyrics_locked);
        });
        // The adjustment page is accessible even at the minimum width.
        // Backing -> Pin -> Adjust, then the return key takes focus.
        for key in ["shift-tab", "shift-tab", "enter"] {
            press(cx, key);
        }
        win.update(cx, |view, w, _| {
            assert!(view.tools.adjusting);
            assert!(view.tools.focus(super::tools::Key::Back).is_focused(w));
        })
        .unwrap();
        let before = player.update(cx, |s, _| {
            (
                s.desktop_lyrics_font_scale,
                s.desktop_lyrics_dark_ink,
                s.desktop_lyrics_theme,
            )
        });
        for key in [
            "tab", "tab", "tab", "space", "tab", "space", "tab", "enter", "tab", "space",
        ] {
            press(cx, key);
        }
        player.update(cx, |s, _| {
            assert_eq!(s.desktop_lyrics_font_scale, before.0);
            assert_eq!(s.desktop_lyrics_dark_ink, !before.1);
            assert_eq!(s.desktop_lyrics_theme, before.2.next());
            assert!(!s.snap.playing);
        });
        press(cx, "escape");
        win.update(cx, |view, w, _| {
            assert!(!view.tools.adjusting);
            assert!(view.tools.focus(super::tools::Key::Adjust).is_focused(w));
        })
        .unwrap();
        cx.simulate_keystrokes(win.into(), "escape");
        cx.run_until_parked();
        player.update(cx, |s, _| assert!(s.desktop_lyrics.is_none()));
    }

    #[test]
    fn theme_cycles_and_round_trips_ids() {
        for theme in DesktopLyricsTheme::ALL {
            assert_eq!(DesktopLyricsTheme::from_id(theme.id()), theme);
        }
        assert_eq!(
            DesktopLyricsTheme::from_id("unknown"),
            DesktopLyricsTheme::ClassicWhite
        );
        let mut cursor = DesktopLyricsTheme::ClassicWhite;
        for _ in 0..DesktopLyricsTheme::ALL.len() {
            cursor = cursor.next();
        }
        assert_eq!(cursor, DesktopLyricsTheme::ClassicWhite);
    }

    #[test]
    fn parse_saved_geometry_supports_legacy_and_sized_formats() {
        assert_eq!(
            parse_saved_geometry("display-1 0.5 0.9"),
            Some(SavedGeometry {
                display: "display-1".into(),
                x_frac: 0.5,
                y_frac: 0.9,
                width: None,
                height: None,
            })
        );
        assert_eq!(
            parse_saved_geometry("display-1 0.25 0.85 820.0 164.0"),
            Some(SavedGeometry {
                display: "display-1".into(),
                x_frac: 0.25,
                y_frac: 0.85,
                width: Some(820.0),
                height: Some(164.0),
            })
        );
        assert_eq!(parse_saved_geometry("display-1 1.5 0.2"), None);
    }
}

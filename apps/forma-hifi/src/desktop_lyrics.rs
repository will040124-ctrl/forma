//! Floating desktop caption window backed by the player's active lyric stage,
//! styled and controlled like a native NetEase Cloud Music desktop lyrics bar.

use forma_ui::ControlFeedback as _;
use forma_ui::{
    ButtonVariant, ControlMetrics, ControlPalette, GlassSheet, GlassTier, Icon, IconButton,
    IconKind, IconSource, ReliefKind, ReliefMotion, SurfaceMaterial, SurfaceMaterialConfig, TimedTransition,
};
use gpui::{
    App, Bounds, Context, FocusHandle, FontWeight, MouseButton, Pixels, Render, Subscription,
    TextAlign, TitlebarOptions, WeakEntity, Window, WindowBackgroundAppearance, WindowBounds,
    WindowControlArea, WindowKind, WindowOptions, div, point, prelude::*, px, rgb, rgba, size,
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

    pub fn name_zh(self) -> &'static str {
        match self {
            Self::ClassicWhite => crate::i18n::text("纯白", "White"),
            Self::NetEaseRed => crate::i18n::text("云红", "Rose"),
            Self::SkyBlue => crate::i18n::text("晴蓝", "Sky"),
            Self::WarmGold => crate::i18n::text("暖金", "Gold"),
            Self::MintGreen => crate::i18n::text("薄荷", "Mint"),
        }
    }

    /// Returns `(sung_hex, waiting_hex, outline_hex)`.
    pub fn colors(self) -> (u32, u32, u32) {
        match self {
            Self::ClassicWhite => (0xffffff, 0xb8cad3, 0x0d1117),
            Self::NetEaseRed => (0xff5a5f, 0xe8eff2, 0x16090c),
            Self::SkyBlue => (0x5cd2ff, 0xdeecf4, 0x09131c),
            Self::WarmGold => (0xffd166, 0xeee8da, 0x171208),
            Self::MintGreen => (0x6bf0b8, 0xddeee7, 0x091712),
        }
    }
}

fn floating_label(
    text: impl Into<gpui::SharedString>,
    color: u32,
    outline: u32,
    align: TextAlign,
) -> gpui::Div {
    floating_label_with_strength(text, color, outline, align, false)
}

fn floating_label_with_strength(
    text: impl Into<gpui::SharedString>,
    color: u32,
    outline: u32,
    align: TextAlign,
    strong_outline: bool,
) -> gpui::Div {
    let text = text.into();
    let apply_align = |d: gpui::Div| match align {
        TextAlign::Left => d.text_left(),
        TextAlign::Center => d.text_center(),
        TextAlign::Right => d.text_right(),
    };
    let (cardinal_alpha, diag_alpha, shadow_alpha) = if strong_outline {
        (0xb4u32, 0x84u32, 0x6cu32)
    } else {
        (0x8cu32, 0x66u32, 0x59u32)
    };
    let mut container = div().relative().w_full().min_w_0();
    for (dx, dy, alpha) in [
        (-0.7, 0.0, cardinal_alpha),
        (0.7, 0.0, cardinal_alpha),
        (0.0, -0.7, cardinal_alpha),
        (0.0, 0.7, cardinal_alpha),
        (-0.55, -0.55, diag_alpha),
        (0.55, -0.55, diag_alpha),
        (-0.55, 0.55, diag_alpha),
        (0.55, 0.55, diag_alpha),
        (0.0, 1.5, shadow_alpha),
    ] {
        container = container.child(
            apply_align(
                div()
                    .absolute()
                    .left(px(dx))
                    .top(px(dy))
                    .w_full()
                    .truncate()
                    .text_color(rgba((outline << 8) | alpha)),
            )
            .child(text.clone()),
        );
    }
    container.child(
        apply_align(div().relative().w_full().truncate().text_color(rgb(color))).child(text),
    )
}

#[derive(Clone, Copy)]
struct ToolStyle {
    accent: u32,
    compact: bool,
    reduced: bool,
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
            now.saturating_duration_since(previous).as_secs_f32().min(0.05)
        });
        let instant = reduced || !visible || !self.visible;
        self.visible = visible;
        let moving = self.mix.step(playing, 0.18, dt, instant);
        self.frame = moving.then_some(now);
        moving
    }
}

fn caption_glass(id: &'static str, radius: f32, opacity: f32, reduced: bool) -> impl IntoElement {
    // The desktop underneath is unknown. Keep the caption glass dark in
    // either app theme, with separate coverage for the controls and text.
    let finish = SurfaceMaterialConfig::new(SurfaceMaterial::AtmosphericSmoke)
        .with_body_opacity(opacity)
        .with_readability(1.)
        .with_reduced_motion(reduced)
        .without_shadow();
    GlassSheet::new(id.into(), GlassTier::Card)
        .radius(radius)
        .material_config(finish)
        .background(ControlPalette::DARK)
}

fn tool_rail(height: f32, reduced: bool) -> gpui::Div {
    div()
        .relative()
        .flex()
        .items_center()
        .h(px(height))
        .px(px(6.))
        .child(caption_glass("dl:toolbar", height * 0.5, 0.93, reduced))
}

fn tool_chip(
    id: &'static str,
    label: &'static str,
    active: bool,
    style: ToolStyle,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    use crate::i18n::text as t;
    let name = match id {
        "dl:earlier" => t("歌词提前半秒", "Show lyrics half a second earlier"),
        "dl:later" => t("歌词延后半秒", "Show lyrics half a second later"),
        "dl:a-minus" => t("缩小歌词", "Decrease lyric size"),
        "dl:a-plus" => t("放大歌词", "Increase lyric size"),
        "dl:theme" => t("切换歌词颜色", "Change lyric color"),
        "dl:trans" => t("显示译文", "Show translation"),
        "dl:backing" => t("显示歌词底板", "Show lyric panel"),
        "dl:lock" => t("启用鼠标穿透", "Enable click-through"),
        "dl:unlock" => t("解除鼠标穿透", "Disable click-through"),
        _ => label,
    };
    let icon = match (style.compact, id) {
        (true, "dl:theme") => Some(IconKind::Appearance),
        (true, "dl:trans") => Some(IconKind::Language),
        (true, "dl:backing") => Some(IconKind::Layers),
        _ => None,
    };
    let ink = if active || id == "dl:theme" { style.accent } else { 0xe6ebf0 };
    let toggle = matches!(id, "dl:lines" | "dl:trans" | "dl:top" | "dl:backing");
    let motion = ReliefMotion::default();
    let kind = ReliefKind::Inscription;
    let content = if let Some(icon) = icon {
        Icon::builtin(icon, 14., ink)
            .relief(motion.clone(), ControlPalette::DARK)
            .into_element()
    } else if toggle {
        ReliefMotion::stable_label(label).into_any_element()
    } else {
        div().min_w_0().truncate().child(label).into_any_element()
    };
    div()
        .id(id)
        .relative()
        .role(gpui::Role::Button)
        .aria_label(name)
        .when(id == "dl:theme", |d| d.aria_description(label))
        .when(toggle, |d| {
            d.aria_toggled(if active { gpui::Toggled::True } else { gpui::Toggled::False })
        })
        .tab_index(0)
        .h(px(24.0))
        .min_w(px(24.0))
        .px(px(if icon.is_some() { 3. } else if crate::i18n::wide() { 4.5 } else { 8. }))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(8.0))
        .text_size(px(12.0))
        .cursor_pointer()
        .text_color(rgb(ink))
        .when(active, |d| d.font_weight(FontWeight::SEMIBOLD))
        .border_1()
        .border_color(rgba(0))
        .focus_visible(|s| s.border_color(rgb(ControlPalette::DARK.focus_ring)))
        .relief_feedback(
            ControlPalette::DARK,
            active && toggle,
            style.reduced,
            kind,
            motion.clone(),
        )
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            on_click(window, cx);
        })
        .child(motion.wrap(content))
}

fn tool_sep() -> gpui::Div {
    div().w(px(1.0)).h(px(14.0)).mx(px(4.0)).bg(rgba(0xffffff26))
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
    prev_focus: FocusHandle,
    play_focus: FocusHandle,
    play_glyph: PlayGlyph,
    next_focus: FocusHandle,
    close_focus: FocusHandle,
    close_icon: IconSource,
    wake: Option<(Instant, gpui::Task<()>)>,
    last_bounds: Option<Bounds<Pixels>>,
    persist_task: Option<gpui::Task<()>>,
    snapshot: Option<forma_audio::Snapshot>,
    _player_updates: Option<Subscription>,
    locked_hover: bool,
    lock_poll: Option<gpui::Task<()>>,
    #[cfg(target_os = "windows")]
    frame: Option<(gpui::Size<Pixels>, f32, bool, bool, bool)>,
    #[cfg(debug_assertions)]
    preview: Option<DesktopLyricsPreview>,
}

#[cfg(debug_assertions)]
pub(crate) struct DesktopLyricsPreview {
    pub time: f64,
    pub show_controls: bool,
    pub locked: bool,
    pub backing: bool,
    pub topmost: bool,
    pub two_line: bool,
    pub font_scale: f32,
    pub theme: DesktopLyricsTheme,
    pub show_translation: bool,
    pub playing: bool,
    pub stage: crate::lyrics_page::LyricStage,
}

struct LyricSlots {
    primary_line: Option<gpui::AnyElement>,
    top_slot: Option<gpui::AnyElement>,
    bottom_slot: Option<gpui::AnyElement>,
    secondary: [Option<String>; 2],
    next_change: Option<f64>,
    placeholder: Option<&'static str>,
}

#[allow(clippy::too_many_arguments)]
fn build_lyric_slots(
    stage: &crate::lyrics_page::LyricStage,
    time: f64,
    size: gpui::Size<Pixels>,
    body_h: f32,
    font_scale: f32,
    two_line: bool,
    word_reveal: bool,
    show_translation: bool,
    show_romanization: bool,
    theme_colors: (u32, u32, u32),
) -> LyricSlots {
    let mut primary_line = None;
    let mut top_slot = None;
    let mut bottom_slot = None;
    let mut secondary = [None, None];
    let mut placeholder = None;

    let next_change = if let Some(index) = stage.lyrics.active(time) {
        let current = &stage.lyrics.lines[index];
        secondary = [
            current.translation.as_ref().filter(|_| show_translation),
            current.romanization.as_ref().filter(|_| show_romanization),
        ]
        .map(|text| text.filter(|text| !text.trim().is_empty()).cloned());
        let has_secondary = secondary.iter().any(Option::is_some);
        let secondary_height = secondary.iter().flatten().count() as f32 * 20.0;

        let voices = stage.responses();
        if two_line && !has_secondary && (stage.lyrics.lines.len() > 1 || !voices.lines.is_empty()) {
            let max_font = ((body_h - 8.0) / 2.4).clamp(13.0, 34.0);
            let font = (f32::from(size.width) / 26.0 * font_scale)
                .clamp(14.0, 34.0)
                .min(max_font);
            let active_on_top = index % 2 == 0;
            let active_align = if active_on_top {
                TextAlign::Left
            } else {
                TextAlign::Right
            };
            let (active_el, next_change) =
                stage.desktop_line(index, time, font, word_reveal, theme_colors, active_align);
            let parts = voices.visible(time, 0.);
            let upcoming = if parts.is_empty() {
                stage.lyrics.lines.get(index + 1).map(|next| next.text.clone()).unwrap_or_default()
            } else {
                parts.iter().map(|&i| voices.lines[i].text.as_str()).collect::<Vec<_>>().join("   ·   ")
            };
            let upcoming_el = if upcoming.is_empty() {
                div().h(px(font * 1.13)).into_any_element()
            } else {
                floating_label(
                    upcoming,
                    theme_colors.1,
                    theme_colors.2,
                    if active_on_top {
                        TextAlign::Right
                    } else {
                        TextAlign::Left
                    },
                )
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(font))
                .line_height(px(font * 1.13))
                .opacity(0.92)
                .into_any_element()
            };
            if active_on_top {
                top_slot = Some(active_el);
                bottom_slot = Some(upcoming_el);
            } else {
                top_slot = Some(upcoming_el);
                bottom_slot = Some(active_el);
            }
            next_change.into_iter().chain(voices.next_boundary(time)).min_by(f64::total_cmp)
        } else {
            let max_font = ((body_h - secondary_height) / 1.95).clamp(13.0, 36.0);
            let font = (f32::from(size.width) / 24.0 * font_scale)
                .clamp(15.0, 36.0)
                .min(max_font);
            let (caption, next_change) = stage.desktop_line(
                index,
                time,
                font,
                word_reveal,
                theme_colors,
                TextAlign::Center,
            );
            primary_line = Some(caption);
            next_change
        }
    } else {
        stage.lyrics.lines.first().map(|first| {
            placeholder = Some(crate::i18n::text("前奏…", "Intro…"));
            first.start
        })
    };

    LyricSlots {
        primary_line,
        top_slot,
        bottom_slot,
        secondary,
        next_change,
        placeholder,
    }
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
        cx.on_focus_lost(window, |this, w, cx| this.focus.focus(w, cx)).detach();
        Self {
            player: player.map(|p| p.downgrade()),
            focus,
            prev_focus: cx.focus_handle(),
            play_focus: cx.focus_handle(),
            play_glyph: PlayGlyph::default(),
            next_focus: cx.focus_handle(),
            close_focus: cx.focus_handle(),
            close_icon: IconSource::builtin(IconKind::Close),
            wake: None,
            last_bounds: Some(bounds),
            persist_task: None,
            snapshot: None,
            _player_updates: player.map(|p| cx.observe(p, |_, _, cx| cx.notify())),
            locked_hover: false,
            lock_poll: None,
            #[cfg(target_os = "windows")]
            frame: None,
            #[cfg(debug_assertions)]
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
                if mods.shift { w.focus_prev(cx); } else { w.focus_next(cx); }
            }
            "escape" if !mods.control && !mods.shift => {
                if !event.is_held {
                    Self::close(self.player.as_ref(), w, cx);
                }
            }
            "l" | "L" if mods.control && mods.shift => {
                if !event.is_held && let Some(player) = &self.player {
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
            self.lock_poll = Some(cx.spawn_in(window, async move |weak, cx| loop {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                let alive = cx.update(|window, cx| {
                    let hovered = crate::window_chrome::cursor_in_top_center(window, 152.0, 38.0);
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
            self.show_toast(crate::i18n::text("桌面歌词已取消鼠标穿透", "Desktop lyrics are unlocked"), accent, cx);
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
            let display = cx
                .displays()
                .into_iter()
                .find(|display| display.uuid().is_ok_and(|uuid| uuid.to_string() == geom.display))?;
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
            .clamp(MIN_WIDTH.min(f32::from(work_area.size.width)), f32::from(work_area.size.width));
        let height = saved_geom
            .and_then(|g| g.height)
            .unwrap_or(DEFAULT_HEIGHT)
            .clamp(MIN_HEIGHT.min(f32::from(work_area.size.height)), f32::from(work_area.size.height));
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

impl Render for DesktopLyrics {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(debug_assertions)]
        let preview_active = self.preview.is_some();
        #[cfg(not(debug_assertions))]
        let preview_active = false;
        if !preview_active {
            self.schedule_persist(window, cx);
        }
        let player = self.player.as_ref().and_then(|p| p.upgrade());
        #[cfg(debug_assertions)]
        let (backing, locked, topmost, two_line, font_scale, theme, show_translation, playing) =
            if let Some(preview) = self.preview.as_ref() {
                (
                    preview.backing,
                    preview.locked,
                    preview.topmost,
                    preview.two_line,
                    preview.font_scale,
                    preview.theme,
                    preview.show_translation,
                    preview.playing,
                )
            } else {
                player.as_ref().map_or(
                    (false, false, true, true, 1.0, DesktopLyricsTheme::ClassicWhite, true, false),
                    |player| {
                        let s = player.read(cx);
                        (
                            s.desktop_lyrics_backing,
                            s.desktop_lyrics_locked,
                            s.desktop_lyrics_topmost,
                            s.desktop_lyrics_two_line,
                            s.desktop_lyrics_font_scale,
                            s.desktop_lyrics_theme,
                            s.show_translation,
                            s.snap.playing,
                        )
                    },
                )
            };
        #[cfg(not(debug_assertions))]
        let (backing, locked, topmost, two_line, font_scale, theme, show_translation, playing) =
            player.as_ref().map_or(
                (false, false, true, true, 1.0, DesktopLyricsTheme::ClassicWhite, true, false),
                |player| {
                    let s = player.read(cx);
                    (
                        s.desktop_lyrics_backing,
                        s.desktop_lyrics_locked,
                        s.desktop_lyrics_topmost,
                        s.desktop_lyrics_two_line,
                        s.desktop_lyrics_font_scale,
                        s.desktop_lyrics_theme,
                        s.show_translation,
                        s.snap.playing,
                    )
                },
            );
        if !preview_active {
            self.sync_lock_poll(locked, window, cx);
        }
        #[cfg(debug_assertions)]
        let show_controls = self
            .preview
            .as_ref()
            .map_or(!locked && window.is_window_hovered(), |p| !p.locked && p.show_controls);
        #[cfg(not(debug_assertions))]
        let show_controls = !locked && window.is_window_hovered();
        #[cfg(debug_assertions)]
        let show_locked_pill = locked
            && self
                .preview
                .as_ref()
                .map_or(self.locked_hover, |p| p.show_controls);
        #[cfg(not(debug_assertions))]
        let show_locked_pill = locked && self.locked_hover;
        let click_through = locked && !show_locked_pill;
        // The keyboard can reveal controls without changing mouse pass-through.
        let keyboard = !preview_active && window.is_window_active() && window.last_input_was_keyboard();
        let show_controls = show_controls || (keyboard && !locked);
        let show_locked_pill = show_locked_pill || (keyboard && locked);
        #[cfg(target_os = "windows")]
        {
            let frame = (
                window.viewport_size(),
                window.scale_factor(),
                backing,
                click_through,
                topmost,
            );
            if self.frame != Some(frame) {
                self.frame = Some(frame);
                window.defer(cx, move |window, _| {
                    crate::window_chrome::lyrics_frame(
                        window,
                        backing.then_some(CORNER_RADIUS),
                        click_through,
                        topmost,
                    );
                });
            }
        }

        let theme_colors = theme.colors();

        let mut placeholder = crate::i18n::text("播放一首歌后显示歌词", "Play a song to see lyrics");
        let mut primary_line: Option<gpui::AnyElement> = None;
        let mut top_slot: Option<gpui::AnyElement> = None;
        let mut bottom_slot: Option<gpui::AnyElement> = None;
        let mut secondary = [None, None];
        let mut redraw = None;

        let size = window.viewport_size();
        let body_h = (f32::from(size.height) - 30.0 - 12.0).max(40.0);

        #[cfg(debug_assertions)]
        if let Some(preview) = self.preview.as_ref() {
            let slots = build_lyric_slots(
                &preview.stage,
                preview.time,
                size,
                body_h,
                font_scale,
                two_line,
                true,
                preview.show_translation,
                false,
                theme_colors,
            );
            primary_line = slots.primary_line;
            top_slot = slots.top_slot;
            bottom_slot = slots.bottom_slot;
            secondary = slots.secondary;
            if let Some(msg) = slots.placeholder {
                placeholder = msg;
            }
        } else if let Some(player) = &player {
            let state = player.read(cx);
            if state.pending_online.is_some()
                || state.now_online.is_some()
                || state.current_track().is_some()
            {
                placeholder = if state.pending_online.is_some() {
                    crate::i18n::text("正在加载歌曲…", "Loading track…")
                } else if state.lyrics_pending {
                    crate::i18n::text("正在获取歌词…", "Loading lyrics…")
                } else {
                    crate::i18n::text("暂无歌词", "No lyrics available")
                };
            }
            if let Some(stage) = state
                .lyric
                .as_ref()
                .filter(|_| state.pending_online.is_none())
            {
                let snapshot = if let Some(snapshot) = self.snapshot.as_mut() {
                    state.engine.update_snapshot(snapshot);
                    snapshot
                } else {
                    self.snapshot.insert(state.engine.snapshot())
                };
                let time = state.lyric_time_at(snapshot);
                let matches_track = state.snapshot_matches_track(snapshot);
                let next_change = if !matches_track {
                    placeholder = crate::i18n::text("等待播放…", "Waiting for playback…");
                    None
                } else {
                    let slots = build_lyric_slots(
                        stage,
                        time,
                        size,
                        body_h,
                        font_scale,
                        two_line,
                        state.word_reveal && !state.reduced,
                        state.show_translation,
                        state.show_romanization,
                        theme_colors,
                    );
                    primary_line = slots.primary_line;
                    top_slot = slots.top_slot;
                    bottom_slot = slots.bottom_slot;
                    secondary = slots.secondary;
                    if let Some(msg) = slots.placeholder {
                        placeholder = msg;
                    }
                    slots.next_change
                };
                if snapshot.playing && matches_track {
                    redraw = next_change.map(|when| {
                        if snapshot.stream_waiting && snapshot.buffered <= 0.04 {
                            0.12
                        } else {
                            (when - time).max(0.0)
                        }
                    });
                }
                if state.lyric_seek_pending(snapshot) {
                    redraw = Some(0.045);
                }
            }
        }
        #[cfg(not(debug_assertions))]
        if let Some(player) = &player {
            let state = player.read(cx);
            if state.pending_online.is_some()
                || state.now_online.is_some()
                || state.current_track().is_some()
            {
                placeholder = if state.pending_online.is_some() {
                    crate::i18n::text("正在加载歌曲…", "Loading track…")
                } else if state.lyrics_pending {
                    crate::i18n::text("正在获取歌词…", "Loading lyrics…")
                } else {
                    crate::i18n::text("暂无歌词", "No lyrics available")
                };
            }
            if let Some(stage) = state
                .lyric
                .as_ref()
                .filter(|_| state.pending_online.is_none())
            {
                let snapshot = if let Some(snapshot) = self.snapshot.as_mut() {
                    state.engine.update_snapshot(snapshot);
                    snapshot
                } else {
                    self.snapshot.insert(state.engine.snapshot())
                };
                let time = state.lyric_time_at(snapshot);
                let matches_track = state.snapshot_matches_track(snapshot);
                let next_change = if !matches_track {
                    placeholder = crate::i18n::text("等待播放…", "Waiting for playback…");
                    None
                } else {
                    let slots = build_lyric_slots(
                        stage,
                        time,
                        size,
                        body_h,
                        font_scale,
                        two_line,
                        state.word_reveal && !state.reduced,
                        state.show_translation,
                        state.show_romanization,
                        theme_colors,
                    );
                    primary_line = slots.primary_line;
                    top_slot = slots.top_slot;
                    bottom_slot = slots.bottom_slot;
                    secondary = slots.secondary;
                    if let Some(msg) = slots.placeholder {
                        placeholder = msg;
                    }
                    slots.next_change
                };
                if snapshot.playing && matches_track {
                    redraw = next_change.map(|when| {
                        if snapshot.stream_waiting && snapshot.buffered <= 0.04 {
                            0.12
                        } else {
                            (when - time).max(0.0)
                        }
                    });
                }
                if state.lyric_seek_pending(snapshot) {
                    redraw = Some(0.045);
                }
            }
        }
        if !preview_active {
            self.schedule_redraw(redraw, window, cx);
        }

        let titlebar = div().h(px(30.0)).flex_none().flex().items_center();
        let pill_metrics = ControlMetrics {
            body_size: 11.0,
            control_radius: 6.0,
            ..ControlMetrics::DEFAULT
        };
        let mut tool_palette = ControlPalette::DARK;
        tool_palette.text = 0xe6ebf0;
        tool_palette.text_muted = 0xaab4bd;
        tool_palette.card_hover = 0x2b323b;
        tool_palette.surface_pressed = 0x363e48;
        let w = f32::from(size.width);
        let reduced = cx.reduce_motion() || player.as_ref().is_some_and(|p| p.read(cx).reduced);
        let pending = player.as_ref().is_some_and(|p| p.read(cx).pending_online.is_some());
        if self.play_glyph.advance(
            Instant::now(),
            playing,
            show_controls && !pending && window.is_visible(),
            reduced,
        ) {
            window.request_animation_frame();
        }
        let tools = ToolStyle {
            accent: theme_colors.0,
            compact: w < if crate::i18n::wide() { 700. } else { 420. },
            reduced,
        };
        let make_close = || {
            let p_close = self.player.clone();
            IconButton::with_icon(
                "desktop-lyrics:close".into(),
                crate::i18n::text("关闭桌面歌词", "Close desktop lyrics"),
                self.close_icon.clone(),
            )
            .variant(ButtonVariant::Ghost)
            .focus(&self.close_focus)
            .size(24.0)
            .icon_size(14.0)
            .on_click(move |_, window, cx| Self::close(p_close.as_ref(), window, cx))
            .into_animated_element(tool_palette, pill_metrics, reduced)
        };
        let titlebar = if show_controls {
            let icon_btn = |id: &'static str, label: &'static str, icon: IconSource, focus: &FocusHandle| {
                IconButton::with_icon(id.into(), label, icon)
                    .variant(ButtonVariant::Ghost)
                    .focus(focus)
                    .size(24.0)
                    .icon_size(if id == "dl:play" { 16. } else { 14. })
            };

            let p_prev = self.player.clone();
            let prev = icon_btn("dl:prev", crate::i18n::text("上一曲", "Previous"), IconSource::builtin(IconKind::Prev), &self.prev_focus)
                .on_click(move |_, _, cx| {
                    if let Some(p) = &p_prev {
                        let _ = p.update(cx, |state, cx| state.step_playback(-1, cx));
                    }
                })
                .into_animated_element(tool_palette, pill_metrics, reduced);

            let p_play = self.player.clone();
            let (label, icon) = if pending {
                (crate::i18n::text("取消加载", "Cancel loading"), IconSource::builtin(IconKind::Stop))
            } else {
                let label = if playing {
                    crate::i18n::text("暂停", "Pause")
                } else {
                    crate::i18n::text("播放", "Play")
                };
                (label, IconSource::PlayPause(self.play_glyph.mix.value()))
            };
            let play = icon_btn("dl:play", label, icon, &self.play_focus)
                .on_click(move |_, _, cx| {
                    if let Some(p) = &p_play {
                        let _ = p.update(cx, |state, cx| state.toggle_play_in(false, cx));
                    }
                })
                .into_animated_element(tool_palette, pill_metrics, reduced);

            let p_next = self.player.clone();
            let next = icon_btn("dl:next", crate::i18n::text("下一曲", "Next"), IconSource::builtin(IconKind::Next), &self.next_focus)
                .on_click(move |_, _, cx| {
                    if let Some(p) = &p_next {
                        let _ = p.update(cx, |state, cx| state.step_playback(1, cx));
                    }
                })
                .into_animated_element(tool_palette, pill_metrics, reduced);

            let p_earlier = self.player.clone();
            let earlier = tool_chip("dl:earlier", "-0.5s", false, tools, move |_, cx| {
                if let Some(p) = &p_earlier {
                    let _ = p.update(cx, |state, cx| state.change_lyric_offset(Some(-500), cx));
                }
            });

            let p_later = self.player.clone();
            let later = tool_chip("dl:later", "+0.5s", false, tools, move |_, cx| {
                if let Some(p) = &p_later {
                    let _ = p.update(cx, |state, cx| state.change_lyric_offset(Some(500), cx));
                }
            });

            let p_smaller = self.player.clone();
            let smaller = tool_chip("dl:a-minus", "A-", false, tools, move |_, cx| {
                if let Some(p) = &p_smaller {
                    let _ = p.update(cx, |state, cx| {
                        state.desktop_lyrics_font_scale = (state.desktop_lyrics_font_scale - 0.1).clamp(0.7, 1.5);
                        state.save_settings();
                        cx.notify();
                    });
                }
            });

            let p_larger = self.player.clone();
            let larger = tool_chip("dl:a-plus", "A+", false, tools, move |_, cx| {
                if let Some(p) = &p_larger {
                    let _ = p.update(cx, |state, cx| {
                        state.desktop_lyrics_font_scale = (state.desktop_lyrics_font_scale + 0.1).clamp(0.7, 1.5);
                        state.save_settings();
                        cx.notify();
                    });
                }
            });

            let p_theme = self.player.clone();
            let theme_btn = tool_chip("dl:theme", theme.name_zh(), false, tools, move |_, cx| {
                if let Some(p) = &p_theme {
                    let _ = p.update(cx, |state, cx| {
                        state.desktop_lyrics_theme = state.desktop_lyrics_theme.next();
                        state.save_settings();
                        cx.notify();
                    });
                }
            });

            let p_lines = self.player.clone();
            let lines_btn = tool_chip("dl:lines", crate::i18n::text("双行", "2 lines"), two_line, tools, move |_, cx| {
                if let Some(p) = &p_lines {
                    let _ = p.update(cx, |state, cx| {
                        state.desktop_lyrics_two_line = !state.desktop_lyrics_two_line;
                        state.save_settings();
                        cx.notify();
                    });
                }
            });

            let p_trans = self.player.clone();
            let trans_btn = tool_chip("dl:trans", crate::i18n::text("译", "Trans."), show_translation, tools, move |_, cx| {
                if let Some(p) = &p_trans {
                    let _ = p.update(cx, |state, cx| {
                        state.show_translation = !state.show_translation;
                        state.save_settings();
                        cx.notify();
                    });
                }
            });

            let p_top = self.player.clone();
            let top_btn = tool_chip("dl:top", crate::i18n::text("置顶", "Pin"), topmost, tools, move |_, cx| {
                if let Some(p) = &p_top {
                    let _ = p.update(cx, |state, cx| {
                        state.desktop_lyrics_topmost = !state.desktop_lyrics_topmost;
                        state.save_settings();
                        cx.notify();
                    });
                }
            });

            let p_back = self.player.clone();
            let backing_btn = tool_chip("dl:backing", crate::i18n::text("底板", "Panel"), backing, tools, move |_, cx| {
                if let Some(p) = &p_back {
                    let _ = p.update(cx, |state, cx| {
                        state.desktop_lyrics_backing = !state.desktop_lyrics_backing;
                        state.save_settings();
                        cx.notify();
                    });
                }
            });

            let p_lock = self.player.clone();
            let lock_btn = tool_chip("dl:lock", crate::i18n::text("穿透", "Lock"), false, tools, move |_, cx| {
                if let Some(p) = &p_lock {
                    let _ = p.update(cx, |state, cx| {
                        state.set_desktop_lyrics_locked(true, cx);
                    });
                }
            });

            let close = make_close();

            let capsule = tool_rail(30., reduced)
                .gap(px(2.))
                .child(prev)
                .child(play)
                .child(next)
                .when(w >= if crate::i18n::wide() { 650. } else { 600. }, |bar| bar.child(tool_sep()).child(earlier).child(later))
                .when(w >= if crate::i18n::wide() { 545. } else { 500. }, |bar| bar.child(tool_sep()).child(smaller).child(larger))
                .child(tool_sep())
                .child(theme_btn)
                .child(lines_btn)
                .child(trans_btn)
                .when(w >= 440.0, |bar| bar.child(top_btn))
                .child(backing_btn)
                .child(tool_sep())
                .child(lock_btn)
                .child(close);

            titlebar
                .child(div().flex_1().h_full().window_control_area(WindowControlArea::Drag))
                .child(capsule)
                .child(div().flex_1().h_full().window_control_area(WindowControlArea::Drag))
        } else if show_locked_pill {
            let p_unlock = self.player.clone();
            let unlock_btn = tool_chip("dl:unlock", crate::i18n::text("解除穿透", "Unlock"), true, tools, move |_, cx| {
                if let Some(p) = &p_unlock {
                    let _ = p.update(cx, |state, cx| {
                        state.set_desktop_lyrics_locked(false, cx);
                    });
                }
            });
            let capsule = tool_rail(28., reduced)
                .gap(px(4.))
                .child(unlock_btn)
                .child(tool_sep())
                .child(make_close());
            titlebar
                .child(div().flex_1().h_full())
                .child(capsule)
                .child(div().flex_1().h_full())
        } else {
            titlebar.when(!locked, |bar| bar.window_control_area(WindowControlArea::Drag))
        };

        let lyrics_body = if let (Some(top), Some(bottom)) = (top_slot, bottom_slot) {
            div()
                .flex_1()
                .min_h_0()
                .overflow_hidden()
                .flex()
                .flex_col()
                .justify_center()
                .gap(px(6.0))
                .child(top)
                .child(bottom)
        } else {
            let placeholder_size = (f32::from(size.width) / 30.0 * font_scale).clamp(15.0, 26.0);
            div()
                .flex_1()
                .min_h_0()
                .overflow_hidden()
                .flex()
                .flex_col()
                .justify_center()
                .gap(px(3.0))
                .child(primary_line.unwrap_or_else(|| {
                    floating_label(placeholder, theme_colors.1, theme_colors.2, TextAlign::Center)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(placeholder_size))
                        .into_any_element()
                }))
                .children(secondary.into_iter().flatten().map(|text| {
                    floating_label_with_strength(text, theme_colors.1, theme_colors.2, TextAlign::Center, true)
                        .line_height(px(18.0))
                        .text_size(px(14.0))
                }))
        };

        div()
            .size_full()
            .relative()
            .overflow_hidden()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::handle_key))
            .when(backing, |root| {
                root.rounded(px(CORNER_RADIUS))
                    .child(caption_glass("dl:panel", CORNER_RADIUS, 0.70, reduced))
            })
            .when(!backing && !locked && show_controls, |root| {
                root.rounded(px(CORNER_RADIUS)).bg(rgba(0x0b0f1428))
            })
            .px(px(22.0))
            .py(px(6.0))
            .flex()
            .flex_col()
            .child(titlebar)
            .child(lyrics_body.when(!locked, |body| body.window_control_area(WindowControlArea::Drag)))
    }
}

#[cfg(debug_assertions)]
fn composite_over_light_and_dark(fg: &image::RgbaImage) -> image::RgbaImage {
    let fw = fg.width();
    let fh = fg.height();
    let pad = 24u32;
    let panel_w = fw + pad * 2;
    let panel_h = fh + pad * 2;
    let div_h = 12u32;
    let total_h = panel_h * 2 + div_h;
    let mut canvas = image::RgbaImage::new(panel_w, total_h);

    for y in 0..total_h {
        for x in 0..panel_w {
            let px_rgb = if y < panel_h {
                let tx = x as f32 / panel_w.max(1) as f32;
                let ty = y as f32 / panel_h.max(1) as f32;
                let wave = ((tx * 5.0 + ty * 3.0).sin() * 0.5 + 0.5) * 14.0;
                let r = (218.0 + 20.0 * tx + wave * 0.6).clamp(215.0, 245.0) as u8;
                let g = (228.0 + 14.0 * ty + wave * 0.5).clamp(225.0, 248.0) as u8;
                let b = (238.0 + 10.0 * (1.0 - ty) + wave * 0.4).clamp(235.0, 252.0) as u8;
                [r, g, b, 255]
            } else if y < panel_h + div_h {
                [28, 32, 38, 255]
            } else {
                let by = (y - panel_h - div_h) as f32 / panel_h.max(1) as f32;
                let bx = x as f32 / panel_w.max(1) as f32;
                let r = (18.0 + 18.0 * bx).clamp(18.0, 36.0) as u8;
                let g = (22.0 + 22.0 * by).clamp(22.0, 44.0) as u8;
                let b = (32.0 + 26.0 * (bx * 0.5 + by * 0.5)).clamp(32.0, 58.0) as u8;
                [r, g, b, 255]
            };
            canvas.put_pixel(x, y, image::Rgba(px_rgb));
        }
    }

    let top_y0 = pad;
    let bot_y0 = panel_h + div_h + pad;
    for y0 in [top_y0, bot_y0] {
        for fy in 0..fh {
            for fx in 0..fw {
                let f = fg.get_pixel(fx, fy).0;
                let fa = f[3] as f32 / 255.0;
                let bg = canvas.get_pixel(pad + fx, y0 + fy).0;
                let blend = |fc: u8, bc: u8| -> u8 {
                    (fc as f32 + bc as f32 * (1.0 - fa))
                        .clamp(0.0, 255.0)
                        .round() as u8
                };
                canvas.put_pixel(
                    pad + fx,
                    y0 + fy,
                    image::Rgba([blend(f[0], bg[0]), blend(f[1], bg[1]), blend(f[2], bg[2]), 255]),
                );
            }
        }
    }
    canvas
}

#[cfg(debug_assertions)]
pub(crate) fn run_capture_mode(dir: PathBuf, cx: &mut App) {
    use crate::lyrics_page::{LoadedLine, LoadedLyrics, LyricStage};
    use std::sync::Arc;

    let _ = std::fs::create_dir_all(&dir);
    let make_words = |start: f64, end: f64, text: &str| -> Vec<(f64, f64, String)> {
        let chars: Vec<char> = text.chars().collect();
        let n = chars.len().max(1);
        let dur = (end - start).max(0.1);
        chars
            .into_iter()
            .enumerate()
            .map(|(i, c)| {
                let ws = start + dur * (i as f64 / n as f64);
                let we = start + dur * ((i + 1) as f64 / n as f64);
                (ws, we, c.to_string())
            })
            .collect()
    };
    let sample_two_line_stage = || {
        LyricStage::new(Arc::new(LoadedLyrics {
            word_timed: true,
            lines: vec![
                LoadedLine {
                    start: 0.0,
                    end: 5.0,
                    text: "听着我爱你Sweety Pie".into(),
                    words: make_words(0.0, 5.0, "听着我爱你Sweety Pie"),
                    ..Default::default()
                },
                LoadedLine {
                    start: 5.0,
                    end: 10.0,
                    text: "就爱得最简单最浪漫".into(),
                    words: make_words(5.0, 10.0, "就爱得最简单最浪漫"),
                    ..Default::default()
                },
                LoadedLine {
                    start: 10.0,
                    end: 15.0,
                    text: "一直这样只有我俩Yes I do".into(),
                    words: make_words(10.0, 15.0, "一直这样只有我俩Yes I do"),
                    ..Default::default()
                },
            ],
        }))
    };
    let sample_single_trans_stage = || {
        LyricStage::new(Arc::new(LoadedLyrics {
            word_timed: true,
            lines: vec![LoadedLine {
                start: 0.0,
                end: 6.0,
                text: "Fly me to the moon, let me play among the stars".into(),
                words: make_words(0.0, 6.0, "Fly me to the moon, let me play among the stars"),
                translation: Some("带我飞向月球，让我在星辰间漫游".into()),
                ..Default::default()
            }],
        }))
    };

    let display = cx.primary_display();
    let work_area = display.as_ref().map_or(
        Bounds {
            origin: point(px(0.0), px(0.0)),
            size: size(px(1280.0), px(720.0)),
        },
        |d| d.visible_bounds(),
    );
    let width = px(DEFAULT_WIDTH);
    let height = px(DEFAULT_HEIGHT);
    let bounds = Bounds {
        origin: point(
            work_area.origin.x + (work_area.size.width - width).max(px(0.0)) * 0.5,
            work_area.origin.y + (work_area.size.height - height).max(px(0.0)) * 0.85,
        ),
        size: size(width, height),
    };
    let options = WindowOptions {
        titlebar: Some(TitlebarOptions {
            title: Some("forma 桌面歌词".into()),
            appears_transparent: true,
            ..Default::default()
        }),
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(MIN_WIDTH), px(MIN_HEIGHT))),
        display_id: display.as_ref().map(|d| d.id()),
        kind: WindowKind::PopUp,
        focus: false,
        is_resizable: true,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    };

    let scenarios = || -> Vec<(&'static str, DesktopLyricsPreview)> {
        vec![
            (
                "two_line_hover.png",
                DesktopLyricsPreview {
                    time: 7.2,
                    show_controls: true,
                    locked: false,
                    backing: false,
                    topmost: true,
                    two_line: true,
                    font_scale: 1.0,
                    theme: DesktopLyricsTheme::WarmGold,
                    show_translation: true,
                    playing: true,
                    stage: sample_two_line_stage(),
                },
            ),
            (
                "two_line_backing_hover.png",
                DesktopLyricsPreview {
                    time: 7.2,
                    show_controls: true,
                    locked: false,
                    backing: true,
                    topmost: true,
                    two_line: true,
                    font_scale: 1.0,
                    theme: DesktopLyricsTheme::WarmGold,
                    show_translation: true,
                    playing: true,
                    stage: sample_two_line_stage(),
                },
            ),
            (
                "two_line_clean.png",
                DesktopLyricsPreview {
                    time: 2.8,
                    show_controls: false,
                    locked: false,
                    backing: false,
                    topmost: true,
                    two_line: true,
                    font_scale: 1.0,
                    theme: DesktopLyricsTheme::WarmGold,
                    show_translation: true,
                    playing: true,
                    stage: sample_two_line_stage(),
                },
            ),
            (
                "single_line_trans_hover.png",
                DesktopLyricsPreview {
                    time: 3.2,
                    show_controls: true,
                    locked: false,
                    backing: false,
                    topmost: true,
                    two_line: false,
                    font_scale: 1.0,
                    theme: DesktopLyricsTheme::SkyBlue,
                    show_translation: true,
                    playing: true,
                    stage: sample_single_trans_stage(),
                },
            ),
            (
                "locked_unlock_pill.png",
                DesktopLyricsPreview {
                    time: 7.2,
                    show_controls: true,
                    locked: true,
                    backing: false,
                    topmost: true,
                    two_line: true,
                    font_scale: 1.0,
                    theme: DesktopLyricsTheme::WarmGold,
                    show_translation: true,
                    playing: true,
                    stage: sample_two_line_stage(),
                },
            ),
        ]
    };

    let mut all_scenarios = scenarios();
    let initial = all_scenarios.remove(0);
    let mut remaining = all_scenarios;

    let handle = cx
        .open_window(options, |window, cx| {
            cx.new(|cx| {
                let mut view = DesktopLyrics::new(None, bounds, window, cx);
                view.preview = Some(initial.1);
                view
            })
        })
        .expect("open desktop lyrics capture window");

    cx.spawn(async move |cx| {
        cx.background_executor().timer(Duration::from_millis(250)).await;
        if let Ok(Ok(img)) = handle.update(cx, |_, window, _| window.render_to_image()) {
            let path = dir.join(initial.0);
            let comp = composite_over_light_and_dark(&img);
            let _ = comp.save(&path);
            println!("CAPTURED {} {}x{}", path.display(), img.width(), img.height());
        } else {
            eprintln!("CAPTURE FAILED for {}", initial.0);
        }

        for (name, scenario) in remaining.drain(..) {
            let _ = handle.update(cx, |view, window, cx| {
                view.preview = Some(scenario);
                window.refresh();
                cx.notify();
            });
            cx.background_executor().timer(Duration::from_millis(250)).await;
            if let Ok(Ok(img)) = handle.update(cx, |_, window, _| window.render_to_image()) {
                let path = dir.join(name);
                let comp = composite_over_light_and_dark(&img);
                let _ = comp.save(&path);
                println!("CAPTURED {} {}x{}", path.display(), img.width(), img.height());
            } else {
                eprintln!("CAPTURE FAILED for {name}");
            }
        }

        let _ = handle.update(cx, |_, window, _| window.remove_window());
        let _ = cx.update(|cx| cx.quit());
    })
    .detach();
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
    fn lyric_toolbar_keeps_hits_fixed_and_dragging_to_a_neighbour_cancels(cx: &mut gpui::TestAppContext) {
        use super::{ToolStyle, tool_chip};
        use gpui::{Bounds, Context, MouseButton, Pixels, Window, div, prelude::*, px};
        use std::{cell::Cell, rc::Rc};

        struct Tools {
            hits: Rc<Cell<[usize; 2]>>,
            bounds: Rc<Cell<[Bounds<Pixels>; 2]>>,
            compact: bool,
        }
        impl Render for Tools {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let style = ToolStyle { accent: 0xe9bc83, compact: self.compact, reduced: true };
                let bounds = self.bounds.clone();
                let mut row = div().flex().items_start().gap(px(2.));
                for (i, (id, label)) in [("dl:lines", "2 lines"), ("dl:trans", "Translation")].into_iter().enumerate() {
                    let hits = self.hits.clone();
                    let active = hits.get()[i] % 2 == 1;
                    row = row.child(tool_chip(id, label, active, style, move |w, _| {
                        let mut counts = hits.get();
                        counts[i] += 1;
                        hits.set(counts);
                        w.refresh();
                    }));
                }
                row.on_children_prepainted(move |b, _, _| bounds.set([b[0], b[1]]))
            }
        }

        for compact in [false, true] {
            let hits = Rc::new(Cell::new([0; 2]));
            let bounds = Rc::new(Cell::new([Bounds::default(); 2]));
            let (_, window) = cx.add_window_view(|_, _| Tools {
                hits: hits.clone(),
                bounds: bounds.clone(),
                compact,
            });
            let original = bounds.get();
            assert!(original.iter().all(|b| b.size.height == px(24.) && b.size.width >= px(24.)));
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
                let up = KeyUpEvent { keystroke: Keystroke::parse(key).unwrap() };
                w.dispatch_event(up.to_platform_input(), cx);
            }).unwrap();
            cx.run_until_parked();
        };
        press(cx, "tab");
        win.update(cx, |view, w, _| assert!(view.prev_focus.is_focused(w))).unwrap();
        press(cx, "tab");
        win.update(cx, |view, w, _| assert!(view.play_focus.is_focused(w))).unwrap();
        press(cx, "tab");
        win.update(cx, |view, w, _| assert!(view.next_focus.is_focused(w))).unwrap();
        press(cx, "shift-tab");
        press(cx, "shift-tab");
        win.update(cx, |view, w, _| assert!(view.prev_focus.is_focused(w))).unwrap();
        press(cx, "shift-tab");
        win.update(cx, |view, w, _| assert!(view.close_focus.is_focused(w))).unwrap();
        let backing = player.update(cx, |s, _| s.desktop_lyrics_backing);
        for key in ["shift-tab", "shift-tab", "space"] {
            press(cx, key);
        }
        player.update(cx, |s, _| {
            assert_ne!(s.desktop_lyrics_backing, backing);
            assert!(!s.snap.playing && !s.desktop_lyrics_locked);
        });
        cx.simulate_keystrokes(win.into(), "escape");
        cx.run_until_parked();
        player.update(cx, |s, _| assert!(s.desktop_lyrics.is_none()));
    }

    #[test]
    fn theme_cycles_and_round_trips_ids() {
        for theme in DesktopLyricsTheme::ALL {
            assert_eq!(DesktopLyricsTheme::from_id(theme.id()), theme);
        }
        assert_eq!(DesktopLyricsTheme::from_id("unknown"), DesktopLyricsTheme::ClassicWhite);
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

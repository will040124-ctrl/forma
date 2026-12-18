use std::time::{Duration, Instant};
mod dock;
mod listening;
mod mad_picker;

use forma_ui::{
    Button, ButtonVariant, Chip, ChipGroup, ChipSelection, ControlPalette, FeatureTile,
    GlassSheet, GlassTier, IconKind, IconSource, MediaScrubber,
    MotionValue, PillSwitch, StepperPreviewRow, SurfaceMaterial, SurfaceMaterialConfig, Tabs,
    TabsVariant, TactileSlider,
};
use gpui::{
    AnimationExt, AnyElement, BoxShadow, ClickEvent, Context, Div, FocusHandle, FontWeight,
    KeyDownEvent, Role, ScrollDelta, ScrollEvent, SpringAnimation, SpringConfig,
    SpringPlayback, Window, div, prelude::*, px, rgb,
};

use crate::{
    lyric_backdrop::StageBackdropMode,
    lyrics_page::{LyricDisplay, LyricStyle},
    state::{AppState, QueueTrack, RepeatMode},
    surface_preferences::SurfaceTarget,
    visual::clock,
};

const IDLE: Duration = Duration::from_millis(3500);
pub(crate) const DOCK_BOTTOM: f32 = 22.0;
pub(crate) const DOCK_RESERVE: f32 = 92.0;
const STAGE_TOOL_TOP: f32 = 18.0;
const STAGE_TOOL_INSET: f32 = 20.0;
const STAGE_ART: f32 = 54.0;

/// A type sample carries the actual stage inks into the compact picker.
pub(crate) fn scene_sample(style: LyricStyle, monogram: bool, system: &gpui::TextSystem) -> Div {
    let (paper, ink, accent) = style.inks();
    let (first, second, family, weight) = match style {
        LyricStyle::Roma => ("罗", "马", "Microsoft YaHei UI", FontWeight::NORMAL),
        LyricStyle::Monet => ("莫", "奈", "Microsoft YaHei UI", FontWeight::NORMAL),
        LyricStyle::Album => ("取", "色", "Microsoft YaHei UI", FontWeight::NORMAL),
        LyricStyle::Mad => ("M", "AD", "Arial Black", FontWeight::BOLD),
        LyricStyle::Coast => ("海", "风电车", "Microsoft YaHei UI", FontWeight::NORMAL),
        LyricStyle::Orbit => ("星", "轨纸页", "Microsoft YaHei UI", FontWeight::NORMAL),
        LyricStyle::Journal => ("构", "筑手稿", "Microsoft YaHei UI", FontWeight::NORMAL),
        LyricStyle::Cut => ("切", "镜", "Microsoft YaHei UI", FontWeight::SEMIBOLD),
        LyricStyle::Scatter => ("星", "图", "Microsoft YaHei UI", FontWeight::NORMAL),
        LyricStyle::Inversion => ("反", "相", "Noto Sans SC", FontWeight::BOLD),
        LyricStyle::Mirror => ("水", "镜", "Microsoft YaHei UI", FontWeight::NORMAL),
        LyricStyle::Strings => ("琴", "弦", "YouYuan", FontWeight::NORMAL),
        LyricStyle::Nebbia => ("雾", "笺", "Microsoft YaHei UI", FontWeight::NORMAL),
        _ => ("滚", "动", "Microsoft YaHei UI", FontWeight::MEDIUM),
    };
    let family = if style.has_performance() && style != LyricStyle::Mad {
        crate::lyrics_page::display_family(system, style).unwrap_or(family)
    } else { family };
    let size = if monogram { 19. } else if style == LyricStyle::Mirror { 18. } else { 15. };
    div()
        .size_full()
        .flex().items_center().justify_center()
        .rounded(px(if monogram { 8. } else { 16. }))
        .bg(rgb(paper))
        .font_family(family)
        .font_weight(weight)
        .text_size(px(size))
        .line_height(px(size * 1.26))
        .text_color(rgb(ink))
        .child(div().text_color(rgb(accent)).child(first))
        .when(!monogram, |row| row.child(div().child(second)))
}

fn stage_viewport(w: f32, h: f32, lyrics: bool, artwork: bool) -> (f32, f32, f32) {
    let width = (w - 60.).clamp(220., 900.);
    let margin = (w - width) * 0.5;
    // At wide sizes the cover and exit button sit beside the lyrics. As the
    // side margins shrink, move the text clear before either corner overlaps.
    let tool = if artwork { STAGE_ART } else { 36. };
    let clearance = STAGE_TOOL_INSET + tool + 8.;
    let overlap = ((clearance + 32. - margin) / 32.).clamp(0., 1.);
    let top = if lyrics { 47. + (STAGE_TOOL_TOP + tool + 8. - 47.) * overlap } else { 47. };
    (width, (h - top - DOCK_RESERVE - 3.).max(1.), top)
}

#[test]
fn immersive_lyrics_keep_the_toolbar_and_dock_clear() {
    for w in (640..=1920).step_by(8) {
        let w = w as f32;
        let (width, height, top) = stage_viewport(w, 420., true, true);
        assert!(top >= STAGE_TOOL_TOP + STAGE_ART + 8.
            || (w - width) * 0.5 >= STAGE_TOOL_INSET + STAGE_ART + 8.);
        assert!(height >= 239.);
        assert!(top + height <= 420. - DOCK_RESERVE);
    }
    assert_eq!(stage_viewport(1200., 760., true, true), (900., 618., 47.));
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum StageTheme {
    #[default]
    Default,
    Cover,
    Custom,
}

pub(crate) struct ImmersiveState {
    pub(crate) enabled: bool,
    // The immersive stage is a temporary view over the current player face.
    prior_lyrics: bool,
    outgoing_lyrics: bool,
    pub(crate) back_to_cover: bool,
    pub(crate) stage_focus: FocusHandle,
    home_dock_focus: FocusHandle,
    dock_focus: FocusHandle,
    sheet_focus: FocusHandle,
    focus_return: Option<FocusHandle>,
    stage: MotionValue,
    sheet: MotionValue,
    dock_fold: MotionValue,
    pub(crate) sheet_open: bool,
    last_pointer: Instant,
    idle: bool,
    idle_timer: Option<gpui::Task<()>>,
    pub(crate) sheet_tab: usize,
    pub(crate) quality_subtab: usize,
    pub(crate) tab_dir: f32,
    pub(crate) quality_subtab_dir: f32,
    picker: Option<usize>,
    theme: StageTheme,
    custom_accent: u32,
    show_cover: bool,
}

impl ImmersiveState {
    pub(crate) fn new(cx: &mut Context<AppState>) -> Self {
        Self {
            enabled: false,
            prior_lyrics: false,
            outgoing_lyrics: false,
            back_to_cover: false,
            stage_focus: cx.focus_handle(),
            home_dock_focus: cx.focus_handle(),
            dock_focus: cx.focus_handle(),
            sheet_focus: cx.focus_handle(),
            focus_return: None,
            stage: crate::hub::navigation::transition(0.0),
            sheet: crate::hub::navigation::transition(0.0),
            dock_fold: crate::hub::navigation::transition(0.0),
            sheet_open: false,
            last_pointer: Instant::now(),
            idle: false,
            idle_timer: None,
            sheet_tab: 2,
            quality_subtab: 0,
            tab_dir: 1.0,
            quality_subtab_dir: 1.0,
            picker: None,
            theme: StageTheme::Default,
            custom_accent: 0x447ac3,
            show_cover: true,
        }
    }

    pub(crate) fn dock_focus(&self, immersive: bool) -> &FocusHandle {
        if immersive { &self.dock_focus } else { &self.home_dock_focus }
    }

    pub(crate) fn palette(
        &self,
        mut palette: ControlPalette,
        cover: u32,
        light: bool,
    ) -> ControlPalette {
        let source = match self.theme {
            StageTheme::Default => return palette,
            StageTheme::Cover => cover,
            StageTheme::Custom => self.custom_accent,
        };
        palette.accent = crate::visual::oklch_contrast_accent(source, palette.surface, light);
        palette.accent_hover = crate::visual::blend_oklch(palette.accent, palette.text, 0.13);
        palette.accent_pressed = crate::visual::blend_oklch(palette.accent, palette.text, 0.23);
        palette.on_accent = if forma_ui::contrast_ratio(0x0a0c0f, palette.accent)
            > forma_ui::contrast_ratio(0xffffff, palette.accent)
        {
            0x0a0c0f
        } else {
            0xffffff
        };
        palette
    }

    pub(crate) fn set_reduced(&mut self, reduced: bool) {
        self.stage.set_reduced(reduced);
        self.sheet.set_reduced(reduced);
        self.dock_fold.set_reduced(reduced);
    }

    pub(crate) fn tick(&mut self, dt: f32, reduced: bool) -> bool {
        self.set_reduced(reduced);
        let target = if self.enabled && self.idle { 1. } else { 0. };
        if self.dock_fold.target() != target {
            self.dock_fold.retarget(target);
        }
        self.stage.step(dt) | self.sheet.step(dt) | self.dock_fold.step(dt)
    }

    pub(crate) fn phase(&self) -> f32 {
        self.stage.value().clamp(0.0, 1.0)
    }

    pub(crate) fn stage_visible(&self) -> bool {
        self.enabled || self.stage.value() > 0.0005
    }

    pub(crate) fn wake(&mut self) -> bool {
        if !self.enabled {
            return false;
        }
        self.last_pointer = Instant::now();
        std::mem::take(&mut self.idle)
    }
}

fn icon(kind: IconKind) -> IconSource {
    IconSource::Builtin(kind)
}

fn volume_icon(volume: f32) -> IconSource {
    if volume <= 0.001 {
        icon(IconKind::VolumeMute)
    } else if volume < 0.55 {
        icon(IconKind::VolumeMid)
    } else {
        icon(IconKind::VolumeHigh)
    }
}

impl AppState {
    pub(crate) fn immersive_entry_button(
        &mut self,
        id: &'static str,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        let enabled = self.immersive.enabled;
        Button::new(id.into(), if enabled { "退出沉浸" } else { "沉浸模式" })
            .with_icon(
                icon(if enabled {
                    IconKind::Minimize
                } else {
                    IconKind::Expand
                }),
                16.0,
            )
            .variant(ButtonVariant::Recessed)
            .square(true)
            .pill()
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                this.set_immersive(!this.immersive.enabled, window, cx);
            }))
            .into_element(
                if id == "play.stage.immersive" && self.lyrics_view {
                    self.stage_backdrop_mode.lyric_palette(self.palette())
                } else {
                    self.palette()
                },
                self.metrics(),
            )
            .aria_keyshortcuts("F")
    }

    pub(crate) fn set_immersive(
        &mut self,
        enabled: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if enabled == self.immersive.enabled { return; }
        if self.immersive.sheet_open {
            self.close_control_center(cx);
            self.immersive.focus_return = None;
        }
        if enabled {
            self.immersive.prior_lyrics = self.lyrics_view;
            self.set_lyrics_view(true, cx);
        } else {
            self.immersive.outgoing_lyrics = self.lyrics_view;
            self.set_lyrics_view(self.immersive.prior_lyrics, cx);
        }
        self.seek_ui.inspector.clear();
        self.full_seek_preview.set(None);
        self.immersive.enabled = enabled;
        self.immersive
            .stage
            .retarget(if enabled { 1.0 } else { 0.0 });
        self.immersive.idle = false;
        self.immersive.last_pointer = Instant::now();
        if enabled {
            self.immersive.stage_focus.focus(window, cx);
        } else {
            self.immersive.idle_timer = None;
            self.hub_focus.focus(window, cx);
        }
        cx.notify();
    }

    pub(crate) fn scene_button(
        &self, id: &'static str, compact: bool, cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        let label = if compact { "样式" } else { self.lyric_style.name_zh() };
        Button::new(id.into(), label)
            .leading_icon(icon(IconKind::Sparkles), 14.)
            .variant(ButtonVariant::Recessed)
            .pill()
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                cx.stop_propagation();
                this.toggle_scene_picker(window, cx);
            }))
            .into_element(self.stage_backdrop_mode.lyric_palette(self.palette()), self.metrics())
            .aria_label("切换歌词样式")
    }

    pub(crate) fn toggle_scene_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.immersive.sheet_open && self.immersive.sheet_tab == 1
            && self.immersive.picker == Some(0)
        {
            self.toggle_control_center(window, cx);
            return;
        }
        self.immersive.sheet_tab = 1;
        if !self.immersive.sheet_open {
            self.toggle_control_center(window, cx);
        }
        self.immersive.picker = Some(0);
        cx.notify();
    }

    pub(crate) fn choose_lyric_scene(&mut self, style: LyricStyle, window: &mut Window, cx: &mut Context<Self>) {
        if self.immersive.sheet_open {
            self.toggle_control_center(window, cx);
        }
        if !self.immersive.enabled {
            self.hub_focus.focus(window, cx);
            if !self.player_showing_lyrics() {
                self.show_player_face(true, cx);
            }
        } else {
            self.immersive.stage_focus.focus(window, cx);
            self.immersive.wake();
        }
        self.select_stage_scene(style, cx);
    }

    pub(crate) fn close_control_center(&mut self, cx: &mut Context<Self>) {
        if !self.immersive.sheet_open {
            return;
        }
        self.immersive.sheet_open = false;
        self.immersive.sheet.retarget(0.0);
        self.immersive.picker = None;
        cx.notify();
    }

    fn toggle_control_center(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let open = !self.immersive.sheet_open;
        self.immersive.sheet_open = open;
        self.immersive.sheet.retarget(if open { 1.0 } else { 0.0 });
        self.immersive.picker = None;
        self.immersive.wake();
        if open {
            self.immersive.focus_return = window.focused(cx);
            self.immersive.sheet_focus.focus(window, cx);
            if self.immersive.sheet_tab == 4 {
                self.refresh_output_devices(cx);
            }
        } else if let Some(focus) = self.immersive.focus_return.take() {
            focus.focus(window, cx);
        }
        cx.notify();
    }

    pub(crate) fn handle_stage_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = event.keystroke.key.as_str();
        let modifiers = event.keystroke.modifiers;
        if self.editor.open {
            if key == "escape" && !event.is_held {
                self.dismiss_editor(window,cx);
                cx.stop_propagation();
            }
            // GPUI's platform text input still needs the original key event.
            return;
        }
        if modifiers.control && !modifiers.alt && !modifiers.platform && key.eq_ignore_ascii_case("k") {
            self.close_control_center(cx);
            if self.search_open {
                self.close_search(cx);
            } else {
                self.open_search(cx);
            }
            cx.stop_propagation();
            return;
        }
        if self.atlas.open && self.atlas_search_editing(window,cx) { return; }
        if self.search_open || self.login_open || self.overlay.read(cx).is_visible() {
            return;
        }
        if self.has_library_modal_open() {
            if key == "escape" {
                self.close_library_modals(cx);
                cx.stop_propagation();
            }
            return;
        }
        if modifiers.control && modifiers.shift && key.eq_ignore_ascii_case("l") && self.desktop_lyrics.is_some() {
            let next = !self.desktop_lyrics_locked;
            self.set_desktop_lyrics_locked(next, cx);
            cx.stop_propagation();
            return;
        }
        if modifiers.control && !modifiers.shift && !modifiers.alt && !modifiers.platform
            && !self.immersive.enabled && !self.immersive.sheet_open
            && let Some(index) = ["1", "2", "3"].iter().position(|&k| k == key)
        {
            self.set_workspace_preset(crate::hub::WorkspacePreset::ALL[index], cx);
            cx.stop_propagation();
            return;
        }
        if modifiers.control || modifiers.alt || modifiers.platform {
            return;
        }
        if event.is_held && matches!(key, "escape" | "backspace" | "f" | "F" | "g" | "G") {
            cx.stop_propagation();
            return;
        }
        match key {
            "f" | "F" if modifiers.shift => window.toggle_fullscreen(),
            "f" | "F" => self.set_immersive(!self.immersive.enabled, window, cx),
            "g" | "G" => self.toggle_control_center(window, cx),
            "l" | "L" if !modifiers.shift && !self.immersive.sheet_open => {
                if !event.is_held {
                    if !self.immersive.enabled {
                        self.hub_focus.focus(window, cx);
                    }
                    self.toggle_player_lyrics(cx);
                }
            }
            "escape" | "backspace" if self.immersive.sheet_open => self.toggle_control_center(window, cx),
            "escape" | "backspace" if self.immersive.enabled => self.set_immersive(false, window, cx),
            "escape" | "backspace" if self.hub_page_target.is_some()
                || self.play_return.is_some() || self.hub_play_handoff.is_some() => {
                self.hub_focus.focus(window, cx);
                self.navigate_back(cx);
            }
            "space" if self.immersive.enabled && self.immersive.stage_focus.is_focused(window) => {
                self.toggle_play_in(false, cx);
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    pub(crate) fn wake_dock_at_deadline(&mut self, window: &Window, cx: &mut Context<Self>) {
        let pointer_in_dock =
            f32::from(window.mouse_position().y) >= f32::from(window.viewport_size().height) - DOCK_RESERVE;
        let keyboard_in_dock = self.immersive.dock_focus.contains_focused(window, cx);
        if pointer_in_dock
            || keyboard_in_dock
            || self.immersive.sheet_open
            || self.full_seek_preview.get().is_some()
        {
            self.immersive.last_pointer = Instant::now();
            self.immersive.idle = false;
            return;
        }
        let idle = self.immersive.last_pointer.elapsed();
        self.immersive.idle = idle >= IDLE;
        if !self.immersive.idle && self.immersive.idle_timer.is_none() {
            self.immersive.idle_timer = Some(cx.spawn(async move |state, cx| {
                cx.background_executor()
                    .timer(IDLE.saturating_sub(idle))
                    .await;
                let _ = state.update(cx, |state, cx| {
                    state.immersive.idle_timer = None;
                    cx.notify();
                });
            }));
        }
    }

    pub(crate) fn instrumental_active(&self) -> bool {
        self.lyric_style.has_performance()
            && self.lyric.as_ref().is_none_or(|s| s.lyrics.lines.is_empty())
            && !self.lyrics_pending && self.pending_online.is_none()
            && (self.current_track().is_some() || self.now_online.is_some())
    }

    pub(crate) fn instrumental_stage(&self, w: f32, h: f32, corner_radius: f32) -> AnyElement {
        LyricDisplay {
            safe_edges: (0., 0.),
            corner_radius,
            song_id: self.stage_song_id(),
            visual: self.track_visual.active(),
            album: self.stage_backdrop.album_colors(self.lyric_style),
            style: self.lyric_style,
            font: self.lyric_fonts.get(self.lyric_style),
            mad_element: self.mad_element(),
            ink_ready: false,
            translation: false,
            romanization: false,
            word_reveal: false,
            reduced: self.reduced,
            browse_line: None,
            scroll_pos: None,
            audio_energy: self.audio_energy,
        }.instrumental(w, h, self.stage_position().unwrap_or(0.), self.transport_duration(), self.analysis.ready.as_deref())
    }

    pub(crate) fn stage_metadata(&self) -> (String, String) {
        if let Some(song) = self.pending_online.as_ref() {
            (song.title.clone(), song.artist.clone())
        } else if let Some(song) = self.now_online.as_ref() {
            (song.title.clone(), song.artist.clone())
        } else if let Some(track) = self.current_track() {
            (track.title.clone(), track.artist.clone())
        } else {
            ("未选择曲目".into(), String::new())
        }
    }

    fn stage_cover(&self, pixels: f32) -> Div {
        let art = self.displayed_art_light();
        if pixels >= 100.0 {
            let breath = self.play_breath.value().clamp(0.0, 1.0);
            let pulse = if self.reduced { 0.0 } else { self.audio_energy.0 * 0.008 * breath };
            let scale = (0.935 + 0.065 * breath) * (1.0 + pulse);
            let scaled_px = (pixels * scale).max(1.0);
            let glow_alpha = (0.16 * breath).clamp(0.0, 0.24);
            let glow = vec![
                BoxShadow::new(
                    px(0.0),
                    px(2.0 + 6.0 * breath),
                    rgb(art[0]).opacity(glow_alpha).into(),
                )
                .blur_radius(px(6.0 + 18.0 * breath)),
            ];
            self.moving_artwork(pixels, scaled_px, glow)
        } else {
            self.moving_artwork(pixels, pixels, vec![])
                .overflow_hidden()
        }
    }

    fn open_playback_from_dock(&mut self, lyrics: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.close_control_center(cx);
        if self.immersive.enabled {
            self.set_immersive(false, window, cx);
        }
        self.hub_focus.focus(window, cx);
        self.show_player_face(lyrics, cx);
    }

    fn dock_track(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        use crate::state::listening_tools::StopAt;
        let (title, artist) = self.stage_metadata();
        let artist = match self.listening.stop {
            Some(StopAt::Deadline(_)) => format!("定时 {} · {artist}",
                clock(self.listening.remaining(Instant::now()).unwrap_or(0) as f64)),
            Some(StopAt::Album) => format!("专辑结束后停 · {artist}"),
            Some(StopAt::Track) => format!("本曲结束后停 · {artist}"),
            None if self.listening.b.is_some() => format!("A–B 第 {} 遍 · {artist}",
                self.snap.section_pass.unwrap_or(1)),
            None => artist,
        };
        let palette = self.palette();
        let cover = self
            .stage_cover(40.0)
            .id("dock-cover")
            .role(Role::Button)
            .aria_label("回到播放页面")
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "enter" && !event.is_held {
                    cx.stop_propagation();
                    this.open_playback_from_dock(false, window, cx);
                }
            }))
            .cursor_pointer()
            .tab_index(0)
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                cx.stop_propagation();
                this.open_playback_from_dock(false, window, cx);
            }));
        let can_download = self.has_online_item();
        let liked = if let Some(id) = self.now_online.as_ref().and_then(|now| now.id.as_ref()) {
            Some(self.saved_song(self.now_online.as_ref().and_then(|song|song.provider.as_deref()),id))
        } else {
            self.selected.map(|idx| self.is_local_track_favorite(idx))
        };
        div()
            .flex()
            .w_full()
            .min_w_0()
            .items_center()
            .gap(px(8.0))
            .child(cover)
            .child(
                div()
                    .id("dock-track-meta")
                    .text_color(rgb(palette.text))
                    .role(Role::Button)
                    .aria_label("打开当前歌词")
                    .aria_keyshortcuts("L")
                    .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                        if event.keystroke.key == "enter" && !event.is_held {
                            cx.stop_propagation();
                            this.open_playback_from_dock(true, window, cx);
                        }
                    }))
                    .tab_index(0)
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        cx.stop_propagation();
                        this.open_playback_from_dock(true, window, cx);
                    }))
                    .child(self.play_motion.label(
                        div()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(13.0))
                            .child(title), false,
                    ))
                    .child(self.play_motion.label(
                        div()
                            .truncate()
                            .text_color(rgb(palette.glass_text_muted()))
                            .text_size(px(11.0))
                            .child(artist), true,
                    )),
            )
            .when(can_download, |row| {
                row.child(
                    Button::new("dock-download".into(), "下载当前单曲")
                        .with_icon(icon(IconKind::Download), 15.0)
                        .variant(ButtonVariant::Ghost)
                        .disabled(self.album_downloading)
                        .square(true)
                        .pill()
                        .on_click(
                            cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.download_current_online(cx)
                            }),
                        )
                        .into_element(palette, self.metrics()),
                )
            })
            .when_some(liked, |row, liked| {
                let btn = Button::new("dock-like".into(), if liked { "取消喜欢" } else { "喜欢" })
                    .with_icon(
                        icon(if liked {
                            IconKind::HeartFilled
                        } else {
                            IconKind::Heart
                        }),
                        15.0,
                    )
                    .variant(if liked {
                        ButtonVariant::Tinted
                    } else {
                        ButtonVariant::Ghost
                    })
                    .square(true)
                    .pill()
                    .on_click(
                        cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_like_current(cx)),
                    )
                    .into_element(palette, self.metrics());
                let pop_id = format!("dock-like-pop:{}", self.like_pop_gen);
                let pop_playback = if self.reduced || self.like_pop_gen == 0 {
                    SpringPlayback::Completed
                } else {
                    SpringPlayback::Running
                };
                row.child(
                    div().relative().child(btn).with_spring(
                        pop_id,
                        SpringAnimation::new(SpringConfig::new(520.0, 32.0, 0.85))
                            .to(1.0)
                            .from(0.0)
                            .playback(pop_playback),
                        |el, p| {
                            let t = p.clamp(0.0, 1.0);
                            let bounce = -3.0 * (4.0 * t * (1.0 - t));
                            el.top(px(bounce))
                        },
                    ),
                )
            })
    }

    pub(crate) fn render_floating_dock(
        &mut self,
        immersive: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = self.palette();
        let metrics = self.metrics();
        let duration = self.transport_duration();
        let track_position = self
            .full_seek_preview
            .get()
            .unwrap_or(self.playhead.value());
        let progress = if duration > 0.0 {
            track_position / duration as f32
        } else {
            0.0
        };
        let dock = dock::Dock::at(self.vw, self.immersive.dock_fold.value());
        if dock.controls == 0. {
            return dock.render(self, immersive, progress, None, cx);
        }
        let min_title = if self.has_online_item() { 192. } else { 160. };
        let identity = div().w(px((dock.width * 0.25).clamp(min_title, 250.)))
            .flex_none().child(self.dock_track(cx));

        let pending = self.pending_online.is_some();
        let play_label = if pending { "取消加载" } else if self.snap.playing { "暂停" } else { "播放" };
        let play_icon = if pending {
            icon(IconKind::Stop)
        } else {
            IconSource::PlayPause(self.play_motion.button.value())
        };
        let controls = div()
            .flex()
            .items_center()
            .justify_center()
            .gap(px(3.0))
            .child(
                Button::new("dock-prev".into(), "上一首")
                    .with_icon(icon(IconKind::Prev), 16.0)
                    .variant(ButtonVariant::Ghost)
                    .square(true)
                    .pill()
                    .disabled(!self.can_step_playback(-1))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.step_playback(-1, cx)))
                    .into_element(palette, metrics),
            )
            .child(
                Button::new("dock-play".into(), play_label)
                .with_icon(play_icon, 18.0)
                .variant(ButtonVariant::Primary)
                .square(true)
                .pill()
                .disabled(
                    !pending && self.tracks.is_empty()
                        && self.online_queue.is_empty()
                        && self.manual_queue.is_empty(),
                )
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_play_in(false, cx)))
                .into_element(palette, metrics),
            )
            .child(
                Button::new("dock-next".into(), "下一首")
                    .with_icon(icon(IconKind::Next), 16.0)
                    .variant(ButtonVariant::Ghost)
                    .square(true)
                    .pill()
                    .disabled(!self.can_step_playback(1))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.step_playback(1, cx)))
                    .into_element(palette, metrics),
            );
        let seek_focus = if immersive { "stage.dock.seek" } else { "home.dock.seek" };
        let volume_focus = if immersive { "stage.dock.vol" } else { "home.dock.vol" };
        let seek = MediaScrubber::new(
            "dock-seek".into(),
            duration as f32,
            track_position,
            &self.focus.get(seek_focus, cx),
            self.full_seek_preview.clone(),
            |this: &mut Self, value, _, cx| this.commit_seek(value, cx),
        )
        .tactile(self.reduced)
        .inspect(self.seek_ui.inspector.clone(), self.seek_ui.waveform.clone())
        .into_element(palette, cx);
        let time = |text: String| {
            div()
                .w(px(32.0))
                .flex_none()
                .text_center()
                .font_family("Consolas")
                .text_size(px(10.0))
                .text_color(rgb(palette.glass_text_muted()))
                .child(text)
        };
        let transport = div()
            .flex_1().min_w_0().flex().items_center().gap(px(5.))
            .when(dock.width >= 720., |row| row.child(time(clock(track_position as f64))))
            .child(div().flex_1().min_w_0().relative().child(seek)
                .when(duration > 0. && self.listening.a.is_some(), |bar| {
                    let mut marks = div().absolute().left(px(7.)).right(px(7.)).top(px(-3.)).h(px(5.));
                    for at in [self.listening.a, self.listening.b].into_iter().flatten() {
                        let x = (at / duration).clamp(0., 1.) as f32;
                        marks = marks.child(div().absolute().left(gpui::relative(x))
                            .w(px(2.)).h_full().rounded_full().bg(rgb(palette.accent)));
                    }
                    bar.child(marks)
                }))
            .child(time(if duration > 0. { clock(duration) } else { "—:—".into() }));
        let volume = self.volume_slider(volume_focus, cx).w_full();
        let volume_cluster = div()
            .id("dock-volume-wheel")
            .flex()
            .items_center()
            .gap(px(2.0))
            .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
                let notches = match event.delta {
                    ScrollDelta::Lines(delta) => delta.y,
                    ScrollDelta::Pixels(delta) => f32::from(delta.y) / 36.0,
                };
                if notches.abs() < 0.001 {
                    return;
                }
                cx.stop_propagation();
                this.adjust_volume(notches * 0.04, cx);
            }))
            .child(
                Button::new(
                    "dock-mute".into(),
                    if self.snap.volume == 0.0 {
                        "恢复音量"
                    } else {
                        "静音"
                    },
                )
                .with_icon(volume_icon(self.snap.volume), 15.5)
                .variant(ButtonVariant::Ghost)
                .square(true)
                .pill()
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_mute(cx)))
                .into_element(palette, metrics),
            )
            .when(dock.width >= 780., |cluster| {
                cluster.child(div().w(px(68.0)).child(volume))
            });
        let tools = div()
            .flex()
            .items_center()
            .gap(px(2.0))
            .when(dock.width >= 870., |row|row.child(self.editor_shortcut(false, "dock:clips", true, palette, cx)))
            .child(volume_cluster)
            .child(
                Button::new(
                    "dock-immersive".into(),
                    if immersive {
                        "退出沉浸"
                    } else {
                        "沉浸模式"
                    },
                )
                .with_icon(
                    icon(if immersive {
                        IconKind::Minimize
                    } else {
                        IconKind::Expand
                    }),
                    15.5,
                )
                .variant(ButtonVariant::Ghost)
                .square(true)
                .pill()
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.set_immersive(!this.immersive.enabled, window, cx)
                }))
                .into_element(palette, metrics)
                .aria_keyshortcuts("F"),
            )
            .child(
                Button::new("dock-center".into(), "控制中心")
                    .with_icon(icon(IconKind::Sliders), 16.0)
                    .variant(ButtonVariant::Ghost)
                    .square(true)
                    .pill()
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.toggle_control_center(window, cx)
                    }))
                    .into_element(palette, metrics)
                    .aria_keyshortcuts("G")
                    .aria_expanded(self.immersive.sheet_open),
            );
        #[cfg(windows)]
        let tools = tools.when(crate::desktop::available(cx), |tools| {
            let open = crate::desktop::mini_open(cx);
            let button = Button::new("dock-mini".into(), if open { "收回迷你播放器" } else { "迷你播放器" })
                .with_icon(icon(IconKind::MiniPlayer), 17.)
                .variant(if open { ButtonVariant::Tinted } else { ButtonVariant::Ghost })
                .square(true).pill()
                .on_click(cx.listener(|_, _, win, cx| crate::desktop::toggle_mini(win, cx)))
                .into_element(palette, metrics);
            tools.child(button)
        });
        let row = div().flex().items_center().gap(px(if dock.width >= 780. { 16. } else { 7. }))
            .child(identity)
            .child(controls.flex_none())
            .child(transport)
            .child(tools.flex_none());
        dock.render(self, immersive, progress, Some(row), cx)
    }

    pub(crate) fn render_immersive_scene(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = self.palette();
        let cover = self.active_play_cover();
        let stage_mode = self.stage_backdrop_mode;
        let rain = matches!(
            stage_mode,
            StageBackdropMode::NebbiaCover | StageBackdropMode::NebbiaNight
        );
        let mut lyric_palette = stage_mode.lyric_palette(palette);
        if stage_mode.is_kinetic() {
            lyric_palette.accent = self.displayed_art_light()[2];
        }
        let view = window.viewport_size();
        let lyrics_face = if self.immersive.enabled {
            self.lyrics_view
        } else {
            self.immersive.outgoing_lyrics
        };
        let show_art = lyrics_face && self.immersive.show_cover
            && !self.lyric_style.hides_side_cover();
        let instrumental = lyrics_face && self.instrumental_active();
        let full = instrumental || (lyrics_face && self.lyric_style.directed()
            && self.lyric.as_ref().is_some_and(|l| !l.lyrics.lines.is_empty()));
        let (width, height, top) = stage_viewport(
            view.width.into(), view.height.into(), lyrics_face, show_art,
        );
        let (width, height) = if full { (view.width.into(), view.height.into()) } else { (width, height) };
        let seek = cx.weak_entity();
        let body = if instrumental {
            self.instrumental_stage(width, height, 0.)
        } else if lyrics_face && let Some(lyric) = &self.lyric
        {
            lyric.render(
                window,
                lyric_palette,
                width,
                height,
                self.lyric_time(),
                LyricDisplay {
                    safe_edges: (top, DOCK_RESERVE + 3.),
                    corner_radius: 0.,
                    song_id: self.stage_song_id(),
                    visual: self.track_visual.active(),
                    album: self.stage_backdrop.album_colors(self.lyric_style),
                    font: self.lyric_fonts.get(self.lyric_style),
                    mad_element: self.mad_element(),
                    ink_ready: rain && self.stage_backdrop.ink_ready(&lyric.lyrics, self.lyric_time()),
                    style: self.lyric_style,
                    translation: self.show_translation,
                    romanization: self.show_romanization,
                    word_reveal: self.word_reveal,
                    reduced: self.reduced,
                    browse_line: self.lyric_browse.map(|(line, _)| line),
                    scroll_pos: Some(self.lyric_scroll_spring.value()),
                    audio_energy: self.audio_energy,
                },
                move |time, _, cx| {
                    let _ = seek.update(cx, |this, cx| this.commit_lyric_seek(time, cx));
                },
            )
        } else {
            let (title, artist) = self.stage_metadata();
            let fallback = if !lyrics_face {
                artist
            } else if self.lyrics_pending {
                "正在获取歌词…".into()
            } else if self.now_online.is_some() || self.selected.is_some() {
                "暂无歌词".into()
            } else {
                String::new()
            };
            div()
                .size_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(8.0))
                .when(!lyrics_face && cover.is_some(), |stage| {
                    stage.child(self.stage_cover((height * 0.60).min(260.0)))
                })
                .child(self.play_motion.label(
                    div().font_weight(FontWeight::SEMIBOLD).text_size(px(26.0)).child(title), false,
                ))
                .child(self.play_motion.label(div().text_size(px(13.0)).child(fallback), true))
                .into_any_element()
        };
        let exit =
            Button::new("immersive-exit".into(), "退出沉浸")
                .with_icon(icon(IconKind::Minimize), 16.0)
                .variant(ButtonVariant::Recessed)
                .square(true)
                .pill()
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.set_immersive(false, window, cx)
                }))
                .into_element(lyric_palette, self.metrics())
                .aria_keyshortcuts("F");
        // The unified full-window stage backdrop is already rendered behind both
        // workspaces in `AppState::render()`. Under desktop transparency, add only
        // a subtle readability wash so both Acrylic desktop and lyric backdrop stay clear.
        div()
            .relative()
            .size_full()
            .overflow_hidden()
            .text_color(rgb(lyric_palette.text))
            .on_mouse_down(gpui::MouseButton::Navigate(gpui::NavigationDirection::Back),
                cx.listener(|this, _, win, cx| {
                    cx.stop_propagation();
                    if this.immersive.sheet_open { this.toggle_control_center(win, cx); }
                    else if this.immersive.enabled { this.set_immersive(false, win, cx); }
                }))
            .when(self.desktop_backdrop && !stage_mode.is_kinetic(), |stage| {
                let scrim = (lyric_palette.canvas << 8)
                    | if !rain && self.theme_light { 0x16 } else { 0x24 };
                stage.child(div().absolute().inset_0().bg(gpui::rgba(scrim)))
            })
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(!full, |s| s.pt(px(top)).pb(px(DOCK_RESERVE + 3.)))
                    .child(
                        div()
                            .id("immersive-lyrics")
                            .w(px(width))
                            .h(px(height))
                            .overflow_hidden()
                            .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
                                let Some(stage) = this
                                    .lyric
                                    .as_ref()
                                    .filter(|_| this.lyric_style.is_scrolling())
                                else {
                                    return;
                                };
                                if stage.lyrics.lines.is_empty() || event.modifiers.control {
                                    return;
                                }
                                let delta = match event.delta {
                                    ScrollDelta::Lines(delta) => delta.y,
                                    ScrollDelta::Pixels(delta) => f32::from(delta.y) / 58.0,
                                };
                                let live =
                                    stage.lyrics.active(this.lyric_time()).unwrap_or(0) as f32;
                                let position = this.lyric_browse.map_or(live, |(line, _)| line);
                                this.lyric_browse = Some((
                                    (position - delta).clamp(
                                        0.0,
                                        stage.lyrics.lines.len().saturating_sub(1) as f32,
                                    ),
                                    Instant::now(),
                                ));
                                cx.stop_propagation();
                                cx.notify();
                            }))
                            .child(body),
                    ),
            )
            .when(
                show_art && cover.is_some(),
                |stage| {
                    stage.child(
                        div()
                            .absolute()
                            .top(px(STAGE_TOOL_TOP))
                            .left(px(STAGE_TOOL_INSET))
                            .child(self.stage_cover(STAGE_ART)),
                    )
                },
            )
            .when(self.immersive.dock_fold.value() < 0.98, |stage| {
                stage.child(
                    div().absolute().top(px(STAGE_TOOL_TOP)).right(px(STAGE_TOOL_INSET))
                        .opacity(1. - self.immersive.dock_fold.value())
                        .flex().items_center().gap(px(6.0))
                        .child(self.editor_shortcut(false, "stage:clips", f32::from(view.width)<850., self.stage_backdrop_mode.lyric_palette(self.palette()),cx))
                        .when(lyrics_face, |tools| {
                            tools.child(self.editor_shortcut(true, "stage:studio", f32::from(view.width)<850., self.stage_backdrop_mode.lyric_palette(self.palette()),cx))
                        })
                        .when(lyrics_face, |tools| {
                            tools.child(self.scene_button("immersive:scenes", f32::from(view.width) < 780., cx))
                        })
                        .child(exit)
                )
            })
            .into_any_element()
    }

    fn volume_slider(&mut self, id: &'static str, cx: &mut Context<Self>) -> gpui::Stateful<Div> {
        let focus = self.focus.get(id, cx);
        let drag = self.volume_drag.clone();
        let mut slider = TactileSlider::new(
            id.into(),
            self.snap.volume,
            0.0,
            1.0,
            &focus,
            drag,
            |this: &mut Self, volume, _, cx| this.adjust_volume(volume - this.snap.volume, cx),
        )
        .label("音量")
        .fill(true)
        .step(0.01)
        .wheel_step(0.04)
        .reduced_motion(self.reduced);
        if id == "center.volume" {
            slider = slider
                .leading_icon(volume_icon(self.snap.volume))
                .trailing_value(format!("{:.0}%", self.snap.volume * 100.0));
        }
        slider.into_element(self.palette(), self.metrics(), cx)
    }

    pub(crate) fn render_control_center(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let phase = self.immersive.sheet.value().clamp(0.0, 1.0);
        if phase <= 0.0005 && !self.immersive.sheet_open {
            return div().into_any_element();
        }
        let palette = self.palette();
        let metrics = self.metrics();
        let width = (self.vw * 0.32).clamp(354.,416.).min(f32::from(window.viewport_size().width) - 24.0);
        let top = if self.immersive.stage_visible() {
            12.0
        } else {
            self.content_top + 12.0
        };
        // Leave the dock reachable. In short windows it already displays the
        // current song, so omit the duplicate header and keep the tabs fixed.
        let available = f32::from(window.viewport_size().height) - top - DOCK_RESERVE - 4.0;
        let show_track = available >= 350.0;
        let status = if self.album_download_status.is_empty() { 0.0 } else { 26.0 };
        let chrome = if show_track { 132.0 } else { 77.0 };
        let max_height = (available - chrome - status).max(80.0);
        let labels = ["封面", "歌词", "控制", "队列", "音质"];
        let focus = self.focus.get("center.tabs", cx);
        let tabs = Tabs::new(
            "center-tabs".into(),
            labels.map(str::to_owned).to_vec(),
            self.immersive.sheet_tab,
            &focus,
            |this: &mut Self, index, _, cx| {
                let prev = this.immersive.sheet_tab;
                this.immersive.tab_dir = if index >= prev { 1.0 } else { -1.0 };
                this.immersive.sheet_tab = index;
                this.immersive.picker = None;
                if index < 2 {
                    this.set_lyrics_view(index == 1, cx);
                }
                if index == 4 {
                    this.refresh_output_devices(cx);
                }
                cx.notify();
            },
        )
        .variant(TabsVariant::Segmented)
        .reduced_motion(self.reduced)
        .into_element(palette, metrics, cx);
        let tab = self.immersive.sheet_tab;
        let tab_dir = self.immersive.tab_dir;
        let inner_w = (width - 26.0).max(240.0);
        let settings = match tab {
            0 => self.center_cover(cx),
            1 => self.center_lyrics(cx),
            2 => self.center_controls(window, cx),
            3 => self.center_queue(cx),
            _ => self.center_quality(inner_w, cx),
        };
        let settings = div().relative().w_full().child(settings).with_spring(
            format!("center-pane:{tab}"),
            SpringAnimation::new(SpringConfig::new(420.0, 34.0, 1.0))
                .to(1.0)
                .from(if self.reduced { 1.0 } else { 0.0 })
                .with_epsilon(0.005)
                .playback(if self.reduced {
                    SpringPlayback::Completed
                } else {
                    SpringPlayback::Running
                }),
            move |pane, p| {
                let t = p.clamp(0.0, 1.0);
                pane.left(px(tab_dir * 14.0 * (1.0 - t))).opacity(t)
            },
        );
        let head = show_track.then(|| div().w_full().flex_none().flex().gap(px(5.)).items_center()
            .child(div().flex_1().min_w_0().child(self.dock_track(cx)))
            .child(Button::new("center:settings".into(),"完整设置")
                .with_icon(icon(IconKind::Settings),16.).pill().square(true).variant(ButtonVariant::Recessed)
                .on_click(cx.listener(|s,_,w,cx|s.open_sound_preferences(w,cx))).into_element(palette,metrics))
            .child(Button::new("center:close".into(),"关闭控制中心")
                .with_icon(icon(IconKind::Close),14.).pill().square(true).variant(ButtonVariant::Ghost)
                .on_click(cx.listener(|s,_,w,cx|s.toggle_control_center(w,cx))).into_element(palette,metrics)));
        let dl_status = (!self.album_download_status.is_empty()).then(|| {
            div()
                .px(px(6.0))
                .text_size(px(11.0))
                .text_color(rgb(palette.glass_text_muted()))
                .truncate()
                .child(self.album_download_status.clone())
        });
        let body = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .children(head)
            .child(div().w_full().flex_none().child(tabs))
            .children(dl_status)
            .child(
                div()
                    .id(format!("center-scroll:{tab}"))
                    .w_full()
                    .max_h(px(max_height))
                    .overflow_y_scroll()
                    .py(px(1.0))
                    .child(settings),
            );
        let above_lyrics = self.immersive.stage_visible() || self.play_card_lyrics_mix() > 0.01;
        let sheet = GlassSheet::new("center-plate".into(), GlassTier::Sheet)
            .material_config(SurfaceMaterialConfig::new(if above_lyrics {
                SurfaceMaterial::CeramicMatte
            } else { SurfaceMaterial::DewFrost })
                .with_body_opacity(0.98).with_optics_intensity(0.22))
            .label("控制中心")
            .animate(false)
            .backdrop(self.surface_backdrop(self.immersive.stage_visible()))
            .into_element(body, palette);
        let panel = div()
            .id("control-center")
            .absolute()
            .top(px(top))
            .right(px(12.0 - (width + 15.0) * (1.0 - phase)))
            .w(px(width.max(1.0)))
            .opacity(phase)
            .occlude()
            .role(Role::Group)
            .aria_label("控制中心")
            .track_focus(&self.immersive.sheet_focus)
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| {
                cx.stop_propagation();
            })
            .on_click(|_, _, cx| {
                cx.stop_propagation();
            })
            .child(sheet);
        if self.immersive.sheet_open {
            div()
                .id("control-center-backdrop")
                .bg(gpui::rgba(0x0a101800 | (phase*38.) as u32))
                .absolute()
                .inset_0()
                .occlude()
                .on_click(cx.listener(|this, _, window, cx| {
                    this.toggle_control_center(window, cx);
                    cx.stop_propagation();
                }))
                .child(panel)
                .into_any_element()
        } else {
            panel.into_any_element()
        }
    }

    fn center_cover(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let (title, artist) = self.stage_metadata();
        let palette = self.palette();
        div()
            .w_full()
            .p(px(12.0))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(7.0))
            .child(self.stage_cover(174.0))
            .child(
                div()
                    .text_size(px(16.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(rgb(palette.glass_text_muted()))
                    .child(artist),
            )
            .child(
                PillSwitch::new(
                    "center-show-cover".into(),
                    self.immersive.show_cover,
                    &self.focus.get("center.cover", cx),
                )
                .label("在歌词舞台显示封面")
                .reduced_motion(self.reduced)
                .on_toggle(|this: &mut Self, show, _, cx| {
                    this.immersive.show_cover = show;
                    cx.notify();
                })
                .into_element(palette, self.metrics(), cx),
            )
            .into_any_element()
    }

    fn center_lyrics(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.palette();
        let metrics = self.metrics();
        let stepper = self.unified_scene_stepper(cx);
        div().flex().flex_col().gap(px(8.0))
            .child(self.editor_shortcuts(cx))
            .child(stepper)
            .child(self.render_lyric_source_controls(palette, metrics, cx))
            .into_any_element()
    }

    fn center_controls(&mut self, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.palette();
        let metrics = self.metrics();
        let repeat = match self.repeat {
            RepeatMode::Off => "关闭循环",
            RepeatMode::All => "列表循环",
            RepeatMode::One => "单曲循环",
        };
        let tiles = div()
            .flex()
            .gap(px(5.0))
            .child(
                FeatureTile::new(
                    "center.repeat".into(),
                    repeat,
                    icon(if self.repeat == RepeatMode::One {
                        IconKind::RepeatOne
                    } else {
                        IconKind::Repeat
                    }),
                )
                    .active(self.repeat != RepeatMode::Off)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.repeat = match this.repeat {
                            RepeatMode::Off => RepeatMode::All,
                            RepeatMode::All => RepeatMode::One,
                            RepeatMode::One => RepeatMode::Off,
                        };
                        this.refresh_playback_successor();
                        this.save_settings();
                        cx.notify();
                    }))
                    .into_element(palette, metrics),
            )
            .child(
                FeatureTile::new("center.desktop".into(), "桌面歌词", icon(IconKind::Lyrics))
                    .active(self.desktop_lyrics.is_some())
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.toggle_desktop_lyrics(window, cx)
                    }))
                    .into_element(palette, metrics),
            )
            .child(
                FeatureTile::new("center.quality".into(), "输出音质", icon(IconKind::Sliders))
                    .navigation(true)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.immersive.tab_dir = 1.0;
                        this.immersive.sheet_tab = 4;
                        this.refresh_output_devices(cx);
                        cx.notify();
                    }))
                    .into_element(palette, metrics),
            );
        let switch = PillSwitch::new(
            "center-transparent".into(),
            self.desktop_backdrop,
            &self.focus.get("center.transparent", cx),
        )
        .label("播放页透明背景")
        .reduced_motion(self.reduced)
        .on_toggle(|this: &mut Self, _, _, cx| this.toggle_desktop_backdrop(cx))
        .into_element(palette, metrics, cx);
        let lyrics_lock_switch = self.desktop_lyrics.is_some().then(|| {
            let sw = PillSwitch::new(
                "center-lyrics-lock".into(),
                self.desktop_lyrics_locked,
                &self.focus.get("center.lyrics_lock", cx),
            )
            .label("桌面歌词鼠标穿透")
            .reduced_motion(self.reduced)
            .on_toggle(|this: &mut Self, locked, _, cx| {
                this.set_desktop_lyrics_locked(locked, cx)
            })
            .into_element(palette, metrics, cx);
            div()
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .text_size(px(12.0))
                .font_weight(FontWeight::MEDIUM)
                .child("桌面歌词鼠标穿透")
                .child(sw)
        });
        let appearance = Tabs::new(
            "center-theme-tabs".into(),
            vec!["默认".into(), "封面主题".into(), "自定义".into()],
            self.immersive.theme as usize,
            &self.focus.get("center.themes", cx),
            |this: &mut Self, index, _, cx| {
                this.immersive.theme =
                    [StageTheme::Default, StageTheme::Cover, StageTheme::Custom][index];
                cx.notify();
            },
        )
        .variant(TabsVariant::Segmented)
        .reduced_motion(self.reduced)
        .into_element(palette, metrics, cx);
        let lights = Button::new(
            "center-light".into(),
            if self.theme_light { "暗色" } else { "亮色" },
        )
        .pill()
        .variant(ButtonVariant::Recessed)
        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
            this.theme_light = !this.theme_light;
            this.save_settings();
            cx.notify();
        }))
        .into_element(palette, metrics);
        let colors = [
            (0x447ac3, "海蓝"),
            (0x2c8a76, "松绿"),
            (0xc67445, "琥珀"),
            (0x9767b5, "黛紫"),
        ];
        let custom = colors.map(|(color, label)| {
            Chip::new(
                label,
                self.immersive.custom_accent == color,
                cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.immersive.custom_accent = color;
                    cx.notify();
                }),
            )
        });
        let mode_tabs = Tabs::new(
            "center-workspace-mode".into(),
            vec!["主画布".into(), "沉浸舞台".into()],
            usize::from(self.immersive.enabled),
            &self.focus.get("center.mode", cx),
            |this: &mut Self, index, window, cx| {
                this.set_immersive(index == 1, window, cx);
                this.immersive.sheet_focus.focus(window, cx);
                this.save_settings();
            },
        )
        .variant(TabsVariant::Segmented)
        .reduced_motion(self.reduced)
        .into_element(palette, metrics, cx);
        let elevation = palette.elevation();
        let toggles_card = div()
            .w_full()
            .flex_none()
            .px(px(10.0))
            .py(px(7.0))
            .rounded(px(forma_ui::RadiusScale::TILE))
            .border_1()
            .border_color(gpui::rgba(elevation.hairline))
            .bg(gpui::rgba(elevation.well_bg))
            .flex()
            .flex_col()
            .gap(px(7.0))
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .text_size(px(12.0))
                    .font_weight(FontWeight::MEDIUM)
                    .child("播放页透明背景")
                    .child(switch),
            )
            .when_some(lyrics_lock_switch, |card, row| {
                card.child(
                    div()
                        .w_full()
                        .pt(px(7.0))
                        .border_t_1()
                        .border_color(gpui::rgba(elevation.hairline))
                        .child(row),
                )
            });
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(div().w_full().flex_none().child(self.volume_slider("center.volume", cx)))
            .child(tiles.flex_none())
            .child(self.listening_panel(cx))
            .child(self.editor_shortcuts(cx))
            .child(div().w_full().flex_none().child(mode_tabs))
            .child(self.unified_scene_stepper(cx))
            .child(toggles_card)
            .child(
                div()
                    .flex()
                    .w_full()
                    .flex_none()
                    .gap(px(6.0))
                    .items_center()
                    .child(div().flex_1().min_w_0().child(appearance))
                    .child(lights),
            )
            .when(self.immersive.theme == StageTheme::Custom, |body| {
                body.child(
                    ChipGroup::new("center-accent".into(), "自定义强调色", Vec::from(custom))
                        .selection(ChipSelection::Single)
                        .compact(true)
                        .into_element(palette, metrics),
                )
            })
            .into_any_element()
    }

    fn toggle_stage_picker(&mut self, item: usize, cx: &mut Context<Self>) {
        self.immersive.picker = (self.immersive.picker != Some(item)).then_some(item);
        cx.notify();
    }

    /// Unified 1-to-1 curated stage scene & lyric style picker: each lyric engine
    /// automatically brings its art-directed companion backdrop and contextual tweaks.
    fn unified_scene_stepper(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.palette();
        let metrics = self.metrics();
        let curated = LyricStyle::CURATED;
        let index = curated
            .iter()
            .position(|style| *style == self.lyric_style)
            .unwrap_or(0);
        let expanded = self.immersive.picker == Some(0);
        let is_nebbia = self.lyric_style == LyricStyle::Nebbia;
        let generation = self.playback_generation;

        let elevation = palette.elevation();
        let option_row = |title: &'static str, group: gpui::Stateful<Div>| {
            div()
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    div()
                        .flex_none()
                        .text_size(px(11.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(palette.glass_text_muted()))
                        .child(title),
                )
                .child(div().min_w_0().flex_1().flex().justify_end().child(group))
        };

        let mut chips = div().w_full().flex().flex_col().gap(px(6.0));
        if expanded {
            let mut samples = div()
                .id("unified-scenes")
                .role(Role::RadioGroup)
                .aria_label("歌词样式")
                .flex().flex_col().gap(px(4.)).pb(px(7.))
                .border_b_1().border_color(gpui::rgba(elevation.hairline));
            let columns = if curated.len() == 9 { 3 } else { 4 };
            for styles in curated.chunks(columns) {
                let mut row = div().w_full().flex().gap(px(4.));
                for &style in styles {
                    let selected = style == self.lyric_style;
                    let sample = div()
                        .id(format!("scene-{}", style.id()))
                        .role(Role::RadioButton)
                        .aria_label(style.name_zh())
                        .aria_toggled(if selected { gpui::Toggled::True } else { gpui::Toggled::False })
                        .tab_index(0).cursor_pointer()
                        .relative().min_w_0().flex_1().h(px(38.))
                        .rounded_full().border_2().p(px(2.))
                        .border_color(if selected { gpui::Hsla::from(rgb(palette.text)) } else { gpui::Hsla::from(gpui::rgba(0)) })
                        .hover(move |s| s.border_color(rgb(palette.glass_text_muted())))
                        .focus_visible(move |s| s.border_color(rgb(palette.focus_ring)))
                        .active(|s| s.opacity(0.8))
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            cx.stop_propagation();
                            if this.playback_generation == generation {
                                this.choose_lyric_scene(style, window, cx);
                            }
                        }))
                        .child(scene_sample(style, false, cx.text_system()));
                    row = row.child(sample);
                }
                samples = samples.child(row);
            }
            chips = chips.child(samples);
        }
        let row = |id: &'static str, title: &'static str, choices: Vec<Chip>| {
            option_row(title, ChipGroup::new(id.into(), title, choices)
                .selection(ChipSelection::Single)
                .compact(true)
                .align_end(true)
                .into_element(palette, metrics))
        };
        let pinned = self.track_visual.pinned();
        let auto = self.auto_scene.enabled;
        let local_auto = auto && self.lyric_sources.local;
        let preview = self.auto_scene.previewing();
        let modes = [(false, "关闭"), (true, "开启")].map(|(value, label)| {
            Chip::new(label, auto == value, cx.listener(move |this, _: &ClickEvent, _, cx| {
                if this.playback_generation == generation && this.auto_scene.enabled != value {
                    this.set_auto_scene(value, cx);
                }
            }))
        });
        chips = chips.child(row("scene-auto", "自动演出匹配", modes.into()));
        let note = |message: String| div()
            .text_size(px(11.5))
            .text_color(rgb(palette.glass_text_muted()))
            .child(message);
        if self.clips.scene_for(generation).is_some() {
            chips = chips.child(note("正在预览片段演出，选择「用于本曲」可保存到这首歌".into()));
        } else if pinned {
            if auto {
                chips = chips.child(note("优先使用这首歌已保存的场景".into()));
            }
        } else if !self.lyric_sources.local {
            if auto {
                chips = chips.child(note("仅匹配本地歌曲，当前沿用全局场景".into()));
            }
        } else if auto || preview || expanded {
            let pick = self.scene_suggestion();
            let matched = self.auto_scene.matched;
            let action = if preview {
                Some("结束预览")
            } else if let Some(pick) = pick.filter(|s| !auto || Some(s.style) != matched.map(|m| m.style)) {
                let prefix = if auto { "下次播放推荐" } else { "推荐" };
                chips = chips.child(note(format!("{prefix}{} · {}", pick.style.name_zh(), pick.reason)));
                Some("预览推荐")
            } else {
                if let Some(active) = matched {
                    chips = chips.child(note(format!("{} · {}", active.style.name_zh(), active.reason)));
                } else if auto {
                    chips = chips.child(note("声音分析不足，沿用全局场景".into()));
                }
                None
            };
            if let Some(label) = action {
                let button = Chip::new(label, preview, cx.listener(move |this, _: &ClickEvent, _, cx| {
                    if this.playback_generation == generation && this.auto_scene.previewing() == preview {
                        this.toggle_scene_preview(cx);
                    }
                }));
                chips = chips.child(option_row(
                    "本次播放",
                    ChipGroup::new("scene-preview".into(), "本次播放", vec![button])
                        .compact(true)
                        .align_end(true)
                        .into_element(palette, metrics),
                ));
            }
        }
        if self.lyric_sources.key.is_some() {
            use crate::state::track_visual::Intensity;
            let clip_scene = self.clips.scene_for(generation).is_some();
            let scope_label = match (pinned, local_auto, preview) {
                _ if clip_scene => "退出片段场景",
                (true, true, _) => "恢复自动",
                (true, false, _) => "恢复全局",
                (_, _, true) => "仅预览",
                (_, true, _) => "自动",
                _ => "全局",
            };
            let scope = [
                Chip::new(scope_label, !pinned,
                    cx.listener(move |this, _: &ClickEvent, _, cx| {
                        if this.playback_generation == generation && this.track_visual.pinned() {
                            this.save_track_scene(None, cx);
                        }
                    })),
                Chip::new(if clip_scene { "用于本曲" } else { "仅这首" }, pinned && !clip_scene, cx.listener(move |this, _: &ClickEvent, _, cx| {
                    if this.playback_generation == generation {
                        this.pin_track_scene(cx);
                    }
                })),
            ];
            chips = chips.child(row("scene-scope", "场景范围", scope.into()));
            if pinned && self.lyric_style.has_performance() {
                let visual = self.track_visual.active();
                let levels = [
                    (Intensity::Static, "静态"),
                    (Intensity::Gentle, "轻柔"),
                    (Intensity::Standard, "标准"),
                ].map(|(level, label)| {
                    Chip::new(label, visual.intensity == level, cx.listener(move |this, _: &ClickEvent, _, cx| {
                        if this.playback_generation == generation {
                            let mut next = this.track_visual.active();
                            next.intensity = level;
                            this.set_performance(next, cx);
                        }
                    }))
                });
                let versions = [(1, "原版"), (2, "变奏")].map(|(version, label)| {
                    Chip::new(label, visual.version == version, cx.listener(move |this, _: &ClickEvent, _, cx| {
                        if this.playback_generation == generation {
                            let mut next = this.track_visual.active();
                            next.version = version;
                            this.set_performance(next, cx);
                        }
                    }))
                });
                chips = chips
                    .child(row("scene-motion", "动效强度", levels.into()))
                    .child(row("scene-version", "编排版本", versions.into()));
            }
        }
        if self.lyric_style.is_kinetic() {
            let style = self.lyric_style;
            let font = self.lyric_fonts.get(style);
            let faces = crate::lyrics_page::LyricFont::PICKS.map(|choice| {
                Chip::new(
                    choice.label(),
                    choice == font,
                    cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.lyric_fonts.set(style, choice);
                        this.save_settings();
                        cx.notify();
                    }),
                )
            });
            chips = chips.child(option_row(
                "字体",
                ChipGroup::new("scene-typography".into(), "当前主题的歌词字体", Vec::from(faces))
                    .selection(ChipSelection::Single)
                    .compact(true)
                    .align_end(true)
                    .into_element(palette, metrics),
            ));
        }
        if self.lyric_style == LyricStyle::Mad && self.lyric_sources.key.is_some() {
            chips = chips.child(self.mad_element_picker(cx));
        }
        if is_nebbia {
            let window_views = [
                (StageBackdropMode::NebbiaNight, "雨夜街景"),
                (StageBackdropMode::NebbiaCover, "封面雾窗"),
            ]
            .map(|(mode, label)| {
                Chip::new(
                    label,
                    self.stage_backdrop_mode == mode,
                    cx.listener(move |this, _: &ClickEvent, _, cx| {
                        if this.playback_generation == generation
                            && this.choose_visual_scene(LyricStyle::Nebbia, mode, cx)
                        {
                            this.save_settings();
                            cx.notify();
                        }
                    }),
                )
            });
            let fog_speeds = [(6.0, "快速"), (8.0, "标准"), (9.5, "慢慢起雾")].map(
                |(seconds, label)| {
                    Chip::new(
                        label,
                        (self.stage_backdrop.recovery() - seconds).abs() < 0.1,
                        cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.stage_backdrop.set_recovery(seconds);
                            cx.notify();
                        }),
                    )
                },
            );
            chips = chips.child(option_row(
                "窗外景致",
                ChipGroup::new("nebbia-view".into(), "窗外景致", Vec::from(window_views))
                    .selection(ChipSelection::Single)
                    .compact(true)
                    .align_end(true)
                    .into_element(palette, metrics),
            ));
            if expanded {
                chips = chips.child(option_row(
                    "起雾速度",
                    ChipGroup::new("fog-speed".into(), "起雾速度", Vec::from(fog_speeds))
                        .selection(ChipSelection::Single)
                        .compact(true)
                        .align_end(true)
                        .into_element(palette, metrics),
                ));
            }
        }
        let switches = [
            Chip::new(
                "译文",
                self.show_translation,
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.show_translation = !this.show_translation;
                    this.save_settings();
                    cx.notify();
                }),
            ),
            Chip::new(
                "罗马音",
                self.show_romanization,
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.show_romanization = !this.show_romanization;
                    this.save_settings();
                    cx.notify();
                }),
            ),
            Chip::new(
                "逐字",
                self.word_reveal,
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.word_reveal = !this.word_reveal;
                    this.save_settings();
                    cx.notify();
                }),
            ),
        ];
        chips = chips.child(option_row(
            "歌词显示",
            ChipGroup::new("lyric-options".into(), "歌词显示", Vec::from(switches))
                .compact(true)
                .align_end(true)
                .into_element(palette, metrics),
        ));

        let preview_badge = scene_sample(self.lyric_style, true, cx.text_system());
        StepperPreviewRow::new(
            "center-unified-scene".into(),
            "沉浸场景",
            self.lyric_style.scene_label_zh(),
        )
        .preview(preview_badge)
        .picker(
            expanded,
            cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_stage_picker(0, cx)),
        )
        .steps(
            cx.listener(move |this, _: &ClickEvent, _, cx| {
                let prev = curated[(index + curated.len() - 1) % curated.len()];
                if this.playback_generation == generation {
                    this.select_stage_scene(prev, cx);
                }
            }),
            cx.listener(move |this, _: &ClickEvent, _, cx| {
                let next = curated[(index + 1) % curated.len()];
                if this.playback_generation == generation {
                    this.select_stage_scene(next, cx);
                }
            }),
        )
        .sub_chips(chips)
        .reduced_motion(self.reduced)
        .into_element(palette, metrics)
        .into_any_element()
    }

    fn center_quality(&mut self, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.palette();
        let metrics = self.metrics();
        let subtab = self.immersive.quality_subtab.min(2);
        let subtabs = Tabs::new(
            "center-quality-subtabs".into(),
            vec!["仪表与链路".into(), "DSP 调音".into(), "设备与输出".into()],
            subtab,
            &self.focus.get("center.quality.subtabs", cx),
            |this: &mut Self, idx, _, cx| {
                let prev = this.immersive.quality_subtab;
                this.immersive.quality_subtab_dir = if idx >= prev { 1.0 } else { -1.0 };
                this.immersive.quality_subtab = idx;
                if idx == 2 {
                    this.refresh_output_devices(cx);
                }
                cx.notify();
            },
        )
        .variant(TabsVariant::Segmented)
        .reduced_motion(self.reduced)
        .into_element(palette, metrics, cx);

        let trigger = self.focus.get("center-output-details", cx);
        let details_btn = Button::new("center-output-details".into(), "详情")
            .variant(ButtonVariant::Ghost)
            .pill()
            .focus(&trigger)
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.overlay.update(cx, |overlay, cx| overlay.open(&trigger, cx));
                this.dialog_focus_pending = true;
                cx.notify();
            }))
            .into_element(palette, metrics);

        let body = match subtab {
            0 => {
                let rg = self
                    .current_track()
                    .map(forma_library::Track::replay_gain)
                    .unwrap_or_default();
                let dsp_status = self.dsp.summary(rg);
                let dsp_active = self.dsp.is_active(rg) && !self.snap.dsd_dop;
                let tune_btn = Button::new("center-dsp-goto".into(), "去调音")
                    .variant(ButtonVariant::Tinted)
                    .pill()
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.immersive.quality_subtab_dir = 1.0;
                        this.immersive.quality_subtab = 1;
                        cx.notify();
                    }))
                    .into_element(palette, metrics);
                let dsp_shortcut = div()
                    .w_full()
                    .rounded(px(forma_ui::RadiusScale::TILE))
                    .p(px(10.0))
                    .bg(gpui::rgba(palette.glass().plate_sub_tint))
                    .border_1()
                    .border_color(gpui::rgba(palette.elevation().cap_border))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .w(px(6.0))
                                            .h(px(6.0))
                                            .rounded_full()
                                            .bg(rgb(if dsp_active {
                                                palette.accent
                                            } else {
                                                palette.text_muted
                                            })),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.5))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(rgb(palette.text))
                                            .child("64-bit DSP 状态"),
                                    ),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(10.5))
                                    .text_color(rgb(palette.text_muted))
                                    .child(if self.snap.dsd_dop {
                                        "DoP v1.1 直通中（自动旁路软件 DSP）".to_owned()
                                    } else {
                                        dsp_status
                                    }),
                            ),
                    )
                    .child(tune_btn);
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(self.render_signal_path(Some(details_btn.into_any_element())))
                    .child(self.render_hifi_meters(width))
                    .child(dsp_shortcut)
                    .into_any_element()
            }
            1 => self.render_dsp_controls("cc", width, cx),
            _ => {
                let qualities = crate::hub::ONLINE_QUALITIES.map(|(choice, label)| {
                    Chip::new(
                        label,
                        self.online_quality == choice,
                        cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.online_quality = choice;
                            this.save_settings();
                            cx.notify();
                        }),
                    )
                });
                let quality_group =
                    ChipGroup::new("center-quality".into(), "在线音质", Vec::from(qualities))
                        .selection(ChipSelection::Single)
                        .into_element(palette, metrics);
                let out_card = div()
                    .w_full()
                    .rounded(px(forma_ui::RadiusScale::TILE))
                    .p(px(10.0))
                    .bg(gpui::rgba(palette.glass().plate_sub_tint))
                    .border_1()
                    .border_color(gpui::rgba(palette.elevation().cap_border))
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(
                        div()
                            .text_size(px(11.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(palette.text))
                            .child("本地音频输出设备"),
                    )
                    .child(self.render_output_settings(details_btn, cx));
                let online_card = div()
                    .w_full()
                    .rounded(px(forma_ui::RadiusScale::TILE))
                    .p(px(10.0))
                    .bg(gpui::rgba(palette.glass().plate_sub_tint))
                    .border_1()
                    .border_color(gpui::rgba(palette.elevation().cap_border))
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .text_size(px(11.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(palette.text))
                            .child("在线流媒体首选音质"),
                    )
                    .child(quality_group);
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(out_card)
                    .child(online_card)
                    .into_any_element()
            }
        };

        let q_dir = self.immersive.quality_subtab_dir;
        let animated_body = div().relative().w_full().child(body).with_spring(
            format!("center-q-pane:{subtab}"),
            SpringAnimation::new(SpringConfig::new(420.0, 34.0, 1.0))
                .to(1.0)
                .from(if self.reduced { 1.0 } else { 0.0 })
                .with_epsilon(0.005)
                .playback(if self.reduced {
                    SpringPlayback::Completed
                } else {
                    SpringPlayback::Running
                }),
            move |pane, p| {
                let t = p.clamp(0.0, 1.0);
                pane.left(px(q_dir * 12.0 * (1.0 - t))).opacity(t)
            },
        );

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(subtabs)
            .child(Button::new("center:all-output".into(),"打开完整音频设置")
                .leading_icon(icon(IconKind::Settings),13.)
                .variant(ButtonVariant::Tinted).pill()
                .on_click(cx.listener(|s,_,w,cx|s.open_sound_preferences(w,cx)))
                .into_element(palette,metrics))
            .child(animated_body)
            .into_any_element()
    }

    fn center_queue(&mut self, cx: &mut Context<Self>) -> AnyElement {
        use crate::hub::QAction;
        let online = !self.online_queue.is_empty();
        let start = if online { self.online_queue_pos + 1 } else { self.selected.map_or(0, |i| i + 1) };
        let source_count = if self.itinerary.scoped { 0 } else if online { self.online_queue.len() } else { self.tracks.len() };
        let manual_count = self.manual_queue.len();
        let count = manual_count + source_count.saturating_sub(start);
        let panel = div().flex().flex_col().w_full().gap(px(6.)).child(self.queue_manager(cx));
        if count == 0 {
            return panel.child(div().py(px(14.0)).text_color(rgb(self.palette().glass_text_muted()))
                .child("暂无待播曲目")).into_any_element();
        }
        panel.child(gpui::uniform_list("center-queue-list", count,
            cx.processor(move |this, rows: std::ops::Range<usize>, _, cx| {
                rows.filter_map(|row| {
                    if let Some(entry) = this.manual_queue.get(row) {
                        let (title, artist) = match &entry.track {
                            QueueTrack::Local(path, cue_start) => this.find_local_track(path, *cue_start)
                                .and_then(|i| this.tracks.get(i).map(|t| {
                                    let detail = this.radio_reason(i).unwrap_or(&t.artist);
                                    (t.title.clone(), detail.to_owned())
                                }))
                                .unwrap_or_else(|| ("曲目不可用".to_owned(), String::new())),
                            QueueTrack::Online(song) => (song.title.clone(), song.artist.clone()),
                        };
                        let action = QAction::Manual { id: entry.id, can_raise: row > 0, can_lower: row + 1 < manual_count };
                        return Some(this.canvas_track_row(row, &title, &artist, action, cx));
                    }
                    let index = start + row.checked_sub(manual_count)?;
                    if online {
                        let song = this.online_queue.get(index)?;
                        Some(this.canvas_track_row(row, &song.title, &song.artist, QAction::QueuedOnline(song.clone()), cx))
                    } else {
                        let track = this.tracks.get(index)?;
                        Some(this.canvas_track_row(row, &track.title, &track.artist, QAction::Local(index), cx))
                    }
                }).collect()
            }))
            .w_full().h(px((count as f32 * 35.0).min((self.vh - 160.0).clamp(124.0, 430.0)))))
            .into_any_element()
    }
}

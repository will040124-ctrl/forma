use std::time::{Duration, Instant};
mod dock;
pub(crate) use dock::DockDisplay;
mod controls;
mod listening;
mod mad_picker;
mod scenes;
pub(crate) use scenes::scene_sample;

use forma_ui::{
    Button, ButtonVariant, Chip, ChipGroup, ChipSelection, ControlPalette,
    GlassSheet, GlassTier, IconKind, IconSource, MediaScrubber,
    MotionValue, PillSwitch, StepperPreviewRow, SurfaceMaterial, SurfaceMaterialConfig, Tabs,
    TabsVariant, TactileSlider,
};
use gpui::{
    AnyElement, BoxShadow, ClickEvent, Context, Div, FocusHandle, FontWeight,
    KeyDownEvent, Role, ScrollDelta, ScrollEvent, Window, div, prelude::*, px, rgb,
};

use crate::{
    lyric_backdrop::StageBackdropMode,
    lyrics_page::{LyricDisplay, LyricStyle},
    state::{AppState, QueueTrack, RepeatMode},
    surface_preferences::SurfaceTarget,
    visual::clock,
};

const IDLE: Duration = Duration::from_secs(3);
// Reserve the same two rows even while the stage fades to its progress line.
pub(crate) const DOCK_BOTTOM: f32 = 2.0;
pub(crate) const LINE_CLEARANCE: f32 = DOCK_BOTTOM + dock::ROW + 6.;
const STAGE_TOOL_TOP: f32 = 18.0;
const STAGE_TOOL_INSET: f32 = 20.0;
const STAGE_ART: f32 = 54.0;

// Scroll only the amount needed to reveal a focused control. GPUI's regular
// overflow containers keep their offset when Tab moves to an offscreen child.
fn reveal_offset(y: f32, limit: f32, top: f32, bottom: f32, height: f32) -> f32 {
    if height <= 0. || bottom <= top {
        return y;
    }
    let shift = if bottom - top > height {
        // If a row wraps past the viewport height, align the edge we
        // entered from and stay still as long as it spans the viewport.
        (height - bottom).max(0.) - top.max(0.)
    } else {
        let margin = ((height - bottom + top) * 0.5).min(5.);
        (margin - top).max(0.) - (bottom + margin - height).max(0.)
    };
    (y + shift).clamp(-limit.max(0.), 0.)
}

#[test]
fn focus_scroll_keeps_visible_rows_still_and_respects_the_edges() {
    assert_eq!(reveal_offset(-30., 100., 20., 50., 80.), -30.);
    assert_eq!(reveal_offset(-30., 100., -10., 20., 80.), -15.);
    assert_eq!(reveal_offset(-30., 100., 70., 100., 80.), -55.);
    assert_eq!(reveal_offset(-90., 100., 70., 100., 80.), -100.);
    assert_eq!(reveal_offset(-5., 100., -10., 20., 80.), 0.);
    assert_eq!(reveal_offset(-5., 100., 2., 82., 80.), -7.);
    assert_eq!(reveal_offset(-30., 100., -20., 180., 80.), -30.);
    assert_eq!(reveal_offset(-30., 200., 90., 200., 80.), -120.);
    assert_eq!(reveal_offset(-120., 200., -120., -10., 80.), -30.);
}

fn stage_viewport(w: f32, h: f32, lyrics: bool, artwork: bool, bottom: f32) -> (f32, f32, f32) {
    let width = (w - 60.).clamp(220., 900.);
    let margin = (w - width) * 0.5;
    // At wide sizes the cover and exit button sit beside the lyrics. As the
    // side margins shrink, move the text clear before either corner overlaps.
    let tool = if artwork { STAGE_ART } else { 36. };
    let clearance = STAGE_TOOL_INSET + tool + 8.;
    let overlap = ((clearance + 32. - margin) / 32.).clamp(0., 1.);
    let top = if lyrics { 47. + (STAGE_TOOL_TOP + tool + 8. - 47.) * overlap } else { 47. };
    (width, (h - top - bottom - 3.).max(1.), top)
}

#[test]
fn immersive_lyrics_keep_the_toolbar_and_dock_clear() {
    for w in (640..=1920).step_by(8) {
        let w = w as f32;
        let (width, height, top) = stage_viewport(w, 420., true, true, LINE_CLEARANCE);
        assert!(top >= STAGE_TOOL_TOP + STAGE_ART + 8.
            || (w - width) * 0.5 >= STAGE_TOOL_INSET + STAGE_ART + 8.);
        assert!(height >= 257.);
        assert!(top + height <= 420. - LINE_CLEARANCE);
    }
    assert_eq!(stage_viewport(1200., 760., true, true, LINE_CLEARANCE), (900., 630., 47.));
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
    tools_focus: FocusHandle,
    dock_focus: FocusHandle,
    sheet_focus: FocusHandle,
    focus_return: Option<FocusHandle>,
    stage: MotionValue,
    sheet: MotionValue,
    gallery: MotionValue,
    pane_offset:MotionValue,
    last_section:Option<usize>,
    tools_fold: MotionValue,
    pub(crate) sheet_open: bool,
    last_pointer: Instant,
    idle: bool,
    idle_timer: Option<(Instant, gpui::Task<()>)>,
    dock: dock::DockState,
    pub(crate) sheet_tab: usize,
    pub(crate) quality_subtab: usize,
    // Four ordinary tabs plus the three separate audio sections.
    section_scrolls: [gpui::ScrollHandle; 7],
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
            tools_focus: cx.focus_handle(),
            dock_focus: cx.focus_handle(),
            sheet_focus: cx.focus_handle(),
            focus_return: None,
            stage: crate::hub::navigation::transition(0.0),
            sheet: crate::hub::navigation::transition(0.0),
            gallery: crate::hub::navigation::transition(0.0),
            pane_offset:crate::hub::navigation::transition(0.),
            last_section:None,
            tools_fold: crate::hub::navigation::transition(0.0),
            sheet_open: false,
            last_pointer: Instant::now(),
            idle: false,
            idle_timer: None,
            dock: dock::DockState::default(),
            sheet_tab: 2,
            quality_subtab: 0,
            section_scrolls: Default::default(),
            picker: None,
            theme: StageTheme::Default,
            custom_accent: 0x447ac3,
            show_cover: true,
        }
    }

    pub(crate) fn dock_focus(&self) -> &FocusHandle {
        &self.dock_focus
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
        self.gallery.set_reduced(reduced);
        self.pane_offset.set_reduced(reduced);
        self.tools_fold.set_reduced(reduced);
    }

    fn center_target(&self) -> SurfaceTarget {
        match self.sheet_tab {
            0 | 1 => SurfaceTarget::Playback,
            3 => SurfaceTarget::Queue,
            _ => SurfaceTarget::Settings,
        }
    }

    fn center_section(&self)->usize {
        if self.sheet_tab<4{self.sheet_tab}else{4+self.quality_subtab.min(2)}
    }
    pub(crate) fn center_scroll(&self) -> &gpui::ScrollHandle {
        &self.section_scrolls[self.center_section()]
    }
    pub(crate) fn tick(&mut self, dt: f32, reduced: bool) -> bool {
        self.set_reduced(reduced);
        let target = if self.enabled && self.idle { 1. } else { 0. };
        if self.tools_fold.target() != target {
            self.tools_fold.retarget(target);
        }
        let section=self.center_section();
        if !self.sheet_open {
            self.last_section=None;
        } else if let Some(previous)=self.last_section.replace(section) && previous!=section {
            // Slide only the new content. Never mount the same focus handles
            // twice, and do not reset the user's scroll offset on tab changes.
            if !reduced{
                let direction=if section>previous{1.}else{-1.};
                self.pane_offset.jump_to(direction + 0.25*self.pane_offset.value());
                self.pane_offset.retarget(0.);
            }
            self.gallery.jump_to(if self.picker==Some(0){1.}else{0.});
        }
        let gallery = if self.picker == Some(0){1.}else{0.};
        if self.sheet_open && matches!(self.sheet_tab, 1 | 2) {
            if self.gallery.target()!=gallery { self.gallery.retarget(gallery); }
        } else if self.sheet_open || self.sheet.value() <= 0.001 {
            self.gallery.jump_to(0.);
        }
        // The sheet travels just past its resting margin. Use the same spring
        // on reversal, with a shorter tail when dismissing the controls.
        let sheet_dt = dt * if self.sheet_open { 1.65 } else { 2.05 };
        self.stage.step(dt) | self.sheet.step(sheet_dt) | self.tools_fold.step(dt)
            | self.gallery.step(dt * 1.55) | self.pane_offset.step(dt * 1.85)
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

impl AppState {
    pub(crate) fn immersive_entry_button(
        &mut self,
        id: &'static str,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        let enabled = self.immersive.enabled;
        Button::new(id.into(), if enabled { crate::i18n::text("退出沉浸", "Exit immersive mode") } else { crate::i18n::text("沉浸模式", "Immersive mode") })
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
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                this.set_immersive(!this.immersive.enabled, window, cx);
            }))
            .into_animated_element(
                if id == "play.stage.immersive" && self.lyrics_view {
                    self.stage_backdrop_mode.lyric_palette(self.palette())
                } else {
                    self.palette()
                },
                self.metrics(),
                self.reduced,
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
        let transport_focused = self.immersive.dock_focus().contains_focused(window, cx);
        if self.full_seek_preview.get().is_none() { self.seek_ui.inspector.clear(); }
        self.immersive.enabled = enabled;
        self.immersive.dock.wake(Instant::now());
        self.immersive
            .stage
            .retarget(if enabled { 1.0 } else { 0.0 });
        self.immersive.idle = false;
        self.immersive.last_pointer = Instant::now();
        if !enabled { self.immersive.idle_timer = None; }
        if !transport_focused {
            if enabled { self.immersive.stage_focus.focus(window, cx); }
            else { self.hub_focus.focus(window, cx); }
        }
        cx.notify();
    }

    pub(crate) fn scene_button(
        &self, id: &'static str, compact: bool, cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        let label = if compact {
            crate::i18n::text("样式", "Style")
        } else {
            self.scenes.active_name(self.stage_backdrop_mode)
                .filter(|name| name.chars().count() <= 7)
                .unwrap_or_else(|| self.lyric_style.name_zh())
        };
        Button::new(id.into(), label)
            .leading_icon(icon(IconKind::Scene), 14.)
            .variant(ButtonVariant::Recessed)
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                cx.stop_propagation();
                this.toggle_scene_picker(window, cx);
            }))
            .into_animated_element(self.stage_backdrop_mode.lyric_palette(self.palette()), self.metrics(),self.reduced)
            .aria_expanded(self.immersive.sheet_open && self.immersive.sheet_tab == 1
                && self.immersive.picker == Some(0))
            .aria_label(crate::i18n::text("切换歌词样式", "Choose lyric style"))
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
        // This shortcut promises the gallery even when the previous visit ended
        // deep in an expanded lyric-source list.
        self.immersive.section_scrolls[1].set_offset(Default::default());
        self.immersive.picker = Some(0);
        self.immersive.gallery.jump_to(1.);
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
        self.cancel_eq_drag();
        self.immersive.sheet_open = false;
        self.immersive.sheet.retarget(0.0);
        self.immersive.picker = None;
        cx.notify();
    }

    fn toggle_control_center(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cancel_eq_drag();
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
        } else {
            let fallback = if self.immersive.enabled { &self.immersive.stage_focus } else { &self.hub_focus };
            self.immersive.focus_return.take().as_ref().unwrap_or(fallback).focus(window, cx);
        }
        cx.notify();
    }

    // The transport stays above the sheet scrim. Keep both reachable, but
    // never leave keyboard focus on a covered workspace or hidden stage tool.
    fn step_stage_focus(&self, reverse: bool, window: &mut Window, cx: &mut Context<Self>) {
        let group = if self.immersive.sheet_open {
            &self.immersive.sheet_focus
        } else {
            &self.immersive.tools_focus
        };
        let inside = |win: &Window, app: &gpui::App| {
            group.contains_focused(win, app) || self.immersive.dock_focus.contains_focused(win, app)
        };
        if inside(window, cx) {
            if reverse { window.focus_prev(cx); } else { window.focus_next(cx); }
            if inside(window, cx) { return; }
        }
        if reverse {
            // The seek bar is the last stop only when a track is seekable.
            let seek = self.pending_online.is_none() && self.transport_duration() > 0.;
            self.focus.get(if seek { "dock.seek" } else { "dock-center" }, cx).focus(window, cx);
        } else {
            group.focus(window, cx);
            window.focus_next(cx);
            if !inside(window, cx) {
                // The tools might still be folded on the first Tab after idle.
                self.immersive.dock_focus.focus(window, cx);
                window.focus_next(cx);
                if !inside(window, cx) {
                    self.focus.get("dock-center", cx).focus(window, cx);
                }
            }
        }
    }

    pub(crate) fn handle_stage_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.scenes.editing() {
            self.studio_key(event,window,cx);
            return;
        }
        if self.navigation_key(event, window, cx) {
            cx.stop_propagation();
            return;
        }
        if self.immersive.wake() {
            cx.notify();
        }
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
            "tab" if self.immersive.sheet_open || self.immersive.enabled => {
                self.step_stage_focus(modifiers.shift, window, cx);
            }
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
            ink: Default::default(),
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
            (crate::i18n::text("未选择曲目", "No track selected").into(), String::new())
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
        self.close_search(cx);
        self.close_control_center(cx);
        if self.immersive.enabled {
            self.set_immersive(false, window, cx);
        }
        self.hub_focus.focus(window, cx);
        self.show_player_face(lyrics, cx);
    }

    fn dock_track(&mut self, palette: ControlPalette, center: bool, cx: &mut Context<Self>) -> impl IntoElement {
        use crate::state::listening_tools::StopAt;
        let (title, artist) = self.stage_metadata();
        let artist = match self.listening.stop {
            Some(StopAt::Deadline(_)) => crate::ui_format!("定时 {} · {artist}", "Sleep timer {} · {artist}",
                clock(self.listening.remaining(Instant::now()).unwrap_or(0) as f64)),
            Some(StopAt::Album) => crate::ui_format!("专辑结束后停 · {artist}", "Stop after album · {artist}"),
            Some(StopAt::Track) => crate::ui_format!("本曲结束后停 · {artist}", "Stop after track · {artist}"),
            None if self.listening.b.is_some() => crate::ui_format!("A–B 第 {} 遍 · {artist}", "A–B pass {} · {artist}",
                self.snap.section_pass.unwrap_or(1)),
            None => artist,
        };
        use forma_ui::{ControlFeedback, ReliefKind, ReliefMotion};
        let side = if center { 43. } else { 36. };
        let radius = crate::hub::cover_corner_radius(side);
        let cover_id = if center { "center:cover" } else { "dock-cover" };
        let meta_id = if center {
            "center:track-meta"
        } else {
            "dock-track-meta"
        };
        let cover_motion = ReliefMotion::default();
        let meta_motion = ReliefMotion::default();
        let cover = div()
            .id(cover_id)
            .relative()
            .size(px(side))
            .flex_none()
            .role(Role::Button)
            .aria_label(crate::i18n::text("回到播放页面", "Back to Now Playing"))
            .rounded(px(radius))
            .cursor_pointer()
            .track_focus(&self.focus.get(cover_id, cx).tab_stop(true))
            .focus_visible(move |s| {
                s.shadow(vec![
                    BoxShadow::new(px(0.), px(0.), rgb(palette.focus_ring).into())
                        .spread_radius(px(1.5)),
                ])
            })
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                cx.stop_propagation();
                this.open_playback_from_dock(false, window, cx);
            }))
            .relief_feedback(
                palette,
                false,
                self.reduced,
                ReliefKind::Inscription,
                cover_motion.clone(),
            )
            .child(cover_motion.wrap(dock::cover_legend(
                self.stage_cover(side),
                palette,
                radius,
                cover_motion.clone(),
            )));
        let meta_label = crate::ui_format!(
            "{title} · {artist}，打开当前歌词",
            "{title} · {artist}, open lyrics"
        );
        let metadata = div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .child(
                self.play_motion.label(
                    div()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(if center { 14. } else { 13. }))
                        .line_height(px(19.))
                        .child(title),
                    false,
                ),
            )
            .child(
                self.play_motion.label(
                    div()
                        .truncate()
                        .text_color(rgb(palette.text_muted).opacity(if center { 1. } else { 0.72 }))
                        .text_size(px(if center { 11.5 } else { 11. }))
                        .line_height(px(16.))
                        .child(artist),
                    true,
                ),
            );
        div()
            .flex()
            .w_full()
            .min_w_0()
            .items_center()
            .gap(px(3.))
            .child(cover.when(center, |c| c.mr(px(1.))))
            .child(
                div()
                    .id(meta_id)
                    .relative()
                    .text_color(rgb(palette.text))
                    .role(Role::Button)
                    .aria_label(meta_label)
                    .aria_keyshortcuts("L")
                    .track_focus(&self.focus.get(meta_id, cx).tab_stop(true))
                    .flex()
                    .flex_col()
                    .justify_center()
                    .flex_1()
                    .min_w_0()
                    .h(px(if center { 43. } else { 40. }))
                    .px(px(4.))
                    .rounded(px(9.))
                    .border_1()
                    .border_color(gpui::rgba(0))
                    .focus_visible(move |s| s.border_color(rgb(palette.focus_ring)))
                    .overflow_hidden()
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        cx.stop_propagation();
                        this.open_playback_from_dock(true, window, cx);
                    }))
                    .relief_feedback(
                        palette,
                        false,
                        self.reduced,
                        ReliefKind::Inscription,
                        meta_motion.clone(),
                    )
                    .child(meta_motion.wrap(metadata)),
            )
            .when(center, |row| row.children(self.center_track_actions(palette, cx)))
    }

    // Use the same fixed targets in the track header and short-window toolbar.
    // The filled heart carries the state without moving the button on a click.
    fn center_track_actions(
        &self, palette: ControlPalette, cx: &Context<Self>,
    ) -> Vec<gpui::Stateful<Div>> {
        let mut actions = Vec::with_capacity(2);
        let face = |button: Button| button.square(true)
            .into_animated_element(palette, self.metrics(), self.reduced)
            .size(px(32.)).flex_none();
        if self.has_online_item() {
            actions.push(face(
                Button::new("center:download".into(), crate::i18n::text("下载当前单曲", "Download track"))
                    .with_icon(icon(IconKind::Download), 15.)
                    .variant(ButtonVariant::Ghost)
                    .on_click(cx.listener(|s, _, _, cx| s.download_current_online(cx))),
            ));
        }
        if let Some(liked) = self.dock_liked() {
            actions.push(face(
                Button::new("center:like".into(), if liked { crate::i18n::text("取消喜欢", "Unlike") } else { crate::i18n::text("喜欢", "Like") })
                    .with_icon(icon(if liked { IconKind::HeartFilled } else { IconKind::Heart }), 15.)
                    .variant(if liked { ButtonVariant::Tinted } else { ButtonVariant::Ghost })
                    .on_click(cx.listener(|s, _, _, cx| s.toggle_like_current(cx))),
            ).aria_toggled(if liked { gpui::Toggled::True } else { gpui::Toggled::False }));
        }
        actions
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
        let bottom = self.hub_bottom_inset();
        let (width, height, top) = stage_viewport(
            view.width.into(), view.height.into(), lyrics_face, show_art, bottom,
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
                    safe_edges: (top, bottom + 3.),
                    corner_radius: 0.,
                    song_id: self.stage_song_id(),
                    visual: self.track_visual.active(),
                    album: self.stage_backdrop.album_colors(self.lyric_style),
                    font: self.lyric_fonts.get(self.lyric_style),
                    mad_element: self.mad_element(),
                    ink: self.stage_backdrop.ink_coverage(lyric, self.lyric_time(), rain),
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
                crate::i18n::text("正在获取歌词…", "Loading lyrics…").into()
            } else if self.now_online.is_some() || self.selected.is_some() {
                crate::i18n::text("暂无歌词", "No lyrics available").into()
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
            Button::new("immersive-exit".into(), crate::i18n::text("退出沉浸", "Exit immersive mode"))
                .with_icon(icon(IconKind::Minimize), 16.0)
                .variant(ButtonVariant::Recessed)
                .square(true)
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.set_immersive(false, window, cx)
                }))
                .into_animated_element(lyric_palette, self.metrics(), self.reduced)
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
                    .when(!full, |s| s.pt(px(top)).pb(px(bottom + 3.)))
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
            .when(self.immersive.tools_fold.value() < 0.98, |stage| {
                stage.child(
                    div().id("immersive-tools").track_focus(&self.immersive.tools_focus)
                        .tab_group().absolute().top(px(STAGE_TOOL_TOP)).right(px(STAGE_TOOL_INSET))
                        .opacity(1. - self.immersive.tools_fold.value())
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
        let focus = self.focus.get(id, cx).tab_stop(true);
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
        .label(crate::i18n::text("音量", "Volume"))
        .volume_fader()
        .fill(true)
        .step(0.01)
        .wheel_step(0.04)
        .reduced_motion(self.reduced);
        if id == "center.volume" {
            let (level, mute) = self.speaker_pose();
            slider = slider
                .leading_icon(IconSource::Volume { level, mute })
                .trailing_value(format!("{:.0}%", self.snap.volume * 100.0));
        }
        slider.into_element(self.center_palette(), self.metrics(), cx)
    }

    fn interface_language_button(&self, palette: ControlPalette, cx: &Context<Self>) -> AnyElement {
        let target = crate::i18n::quick_target();
        Button::new("center:language".into(), target.short_name())
            .variant(ButtonVariant::Ghost)
            .square(true)
            .on_click(cx.listener(move |s, _, _, cx| {
                cx.stop_propagation();
                s.toggle_ui_language(cx);
            }))
            .into_animated_element(palette, self.metrics(), self.reduced)
            .flex_none().size(px(32.)).text_size(px(11.5))
            .font_weight(FontWeight::SEMIBOLD)
            .aria_label(crate::ui_format!("切换到 {}", "Switch to {}", target.native_name()))
            .into_any_element()
    }

    fn center_row(&self, key: &'static str, cx: &mut Context<Self>) -> Div {
        self.settings_focus_row("center", key, cx)
    }

    /// Wrap a single row, which may contain several controls or wrap onto
    /// multiple lines. A section can be visible behind the control center,
    /// so each surface needs its own focus handles and scroll position.
    pub(crate) fn settings_focus_row(
        &self, prefix: &'static str, key: &str, cx: &mut Context<Self>,
    ) -> Div {
        self.settings_focus_region(prefix, key, None, cx)
    }

    fn settings_focus_region(
        &self, prefix: &'static str, key: &str, header: Option<(FocusHandle, f32)>,
        cx: &mut Context<Self>,
    ) -> Div {
        let (section, scroll) = if prefix == "hub" {
            (self.settings_section, self.settings_scroll().clone())
        } else {
            (self.immersive.center_section(), self.immersive.center_scroll().clone())
        };
        // A non-tabbable parent measures translated rows after layout.
        let scope = format!("settings.row.{prefix}.{section}.{key}");
        let focus = self.focus.get(&scope, cx);
        let scope = gpui::ElementId::Name(scope.into());
        div().w_full().min_w_0().flex_none().track_focus(&focus)
            .on_children_prepainted(move |items, w, cx| {
                if !w.last_input_was_keyboard() || !focus.contains_focused(w, cx) { return; }
                let [row] = items.as_slice() else { return; };
                // A stepper can contain a gallery taller than the viewport.
                // Its nested rows own scrolling once focus leaves the header.
                let bottom = if let Some((body, height)) = &header {
                    if body.contains_focused(w, cx) { return; }
                    row.bottom().min(row.top() + px(*height))
                } else {
                    row.bottom()
                };
                let viewport = scroll.bounds();
                if viewport.size.height <= px(0.) || bottom <= row.top() { return; }
                // A wheel event doesn't change GPUI's input modality. Reveal
                // the focused child once, then leave manual scrolling alone.
                let Some(target) = w.focused(cx) else { return; };
                let entered = w.with_global_id(scope.clone(), |id, w| {
                    w.with_element_state(id, |previous: Option<FocusHandle>, _| {
                        (previous.as_ref() != Some(&target), target)
                    })
                });
                if !entered { return; }
                let offset = scroll.offset();
                let y = px(reveal_offset(
                    offset.y.into(), scroll.max_offset().y.into(),
                    (row.top() - viewport.top()).into(), (bottom - viewport.top()).into(),
                    viewport.size.height.into(),
                ));
                if (y - offset.y).abs() <= px(0.5) { return; }
                let scroll = scroll.clone();
                w.defer(cx, move |w, _| {
                    if scroll.offset() == offset {
                        scroll.set_offset(gpui::point(offset.x, y));
                        w.refresh();
                    }
                });
            })
    }

    fn center_palette(&self) -> ControlPalette {
        let mut palette = self.palette();
        if self.surfaces.get(self.immersive.center_target()) != SurfaceMaterial::CeramicMatte {
            palette.text_muted = palette.glass_text_muted();
        }
        palette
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
        // A rapid Tab can revisit an outgoing control before the last frame
        // unmounts it. The visible opener is outside the fading panel.
        if !self.immersive.sheet_open && self.immersive.sheet_focus.contains_focused(window, cx) {
            self.focus.get("dock-center", cx).focus(window, cx);
        }
        let palette = self.center_palette();
        let metrics = self.metrics();
        let top = if self.immersive.stage_visible() {
            12.0
        } else {
            self.content_top + 12.0
        };
        // Leave the dock reachable. In short windows it already displays the
        // current song, so omit the duplicate header and keep the tabs fixed.
        let available = f32::from(window.viewport_size().height) - top - LINE_CLEARANCE - 4.0;
        let show_track = available >= 350.0;
        // Settings and Close share the tab strip on short screens. Leave
        // space for the selection glyph beside longer captions.
        let min_width = match (crate::i18n::wide(), show_track) {
            (true, false) => 448.,
            (true, true) => 432.,
            _ => 398.,
        };
        let width = (self.vw * 0.34).clamp(min_width, 464.)
            .min(f32::from(window.viewport_size().width) - 24.0);
        let status = if self.download_status.is_empty() { 0.0 } else { 28.0 };
        let chrome = if show_track { 136.0 } else { 74.0 };
        let max_height = (available - chrome - status).max(80.0);
        let labels = [
            crate::i18n::text("封面", "Cover"),
            crate::i18n::text("歌词", "Lyrics"),
            crate::i18n::text("控制", "Controls"),
            crate::i18n::text("队列", "Queue"),
            crate::i18n::text("音质", "Audio"),
        ];
        let focus = self.focus.get("center.tabs", cx);
        let tabs = Tabs::new(
            "center-tabs".into(),
            labels.map(str::to_owned).to_vec(),
            self.immersive.sheet_tab,
            &focus,
            |this: &mut Self, index, _, cx| {
                this.cancel_eq_drag();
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
        .variant(TabsVariant::Navigation)
        .show_marker(false)
        .reduced_motion(self.reduced)
        .into_element(palette,forma_ui::ControlMetrics{
            body_size: if !show_track {12.} else {13.},
            ..metrics
        },cx);
        let tab = self.immersive.sheet_tab;
        let section = self.immersive.center_section();
        let inner_w = (width - 28.0).max(240.0);
        let settings = match tab {
            0 => self.center_cover(cx),
            1 => self.center_lyrics(cx),
            2 => self.center_controls(show_track, inner_w, cx),
            3 => self.center_queue(max_height, cx),
            _ => self.center_quality(inner_w, cx),
        };
        let gear=Button::new("center:settings".into(),crate::i18n::text("完整设置", "Settings"))
            .with_icon(icon(IconKind::Settings),16.).square(true).variant(ButtonVariant::Ghost)
            .on_click(cx.listener(|s,_,w,cx|s.open_sound_preferences(w,cx)))
            .into_animated_element(palette,metrics,self.reduced)
            .size(px(32.)).flex_none();
        let close=Button::new("center:close".into(),crate::i18n::text("关闭控制中心", "Close Control Center"))
            .with_icon(icon(IconKind::Close),14.).square(true).variant(ButtonVariant::Ghost)
            .on_click(cx.listener(|s,_,w,cx|s.toggle_control_center(w,cx)))
            .into_animated_element(palette,metrics,self.reduced)
            .size(px(32.)).flex_none().aria_keyshortcuts("Escape");
        let chip_bar = div().w_full().flex_none().flex().gap(px(4.)).items_center()
            .child(div().relative().min_w_0().flex_1()
                .child(controls::tab_seat(palette, labels.len(), tab, self.reduced))
                .child(tabs));
        let (head,tab_strip)=if show_track{
            let head=div().w_full().flex_none().flex().gap(px(2.)).items_center()
                .child(div().flex_1().min_w_0().child(self.dock_track(palette,true,cx)))
                .child(div().w(px(1.)).flex_none().h(px(17.)).mx(px(5.)).bg(rgb(palette.text).opacity(0.13)))
                .child(self.interface_language_button(palette, cx))
                .child(gear).child(close);
            (Some(head),chip_bar)
        }else{
            // A compact sheet must always offer a way out and back into
            // settings, even if the current tab has no track header.
            (None,chip_bar.child(gear).child(close))
        };
        if self.reduced || window.last_input_was_keyboard() {
            self.immersive.pane_offset.jump_to(0.);
        }
        let section_shift = self.immersive.pane_offset.value().clamp(-1., 1.);
        let dl_status = (!self.download_status.is_empty()).then(|| {
            div()
                .px(px(6.0))
                .text_size(px(11.0))
                .text_color(rgb(palette.glass_text_muted()))
                .truncate()
                .child(self.download_status.clone())
        });
        let body = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .children(head)
            .child(tab_strip)
            .children(dl_status)
            .child(div().relative().w_full().flex_none()
                .child(div()
                    .id(format!("center-scroll:{section}"))
                    .track_scroll(self.immersive.center_scroll())
                    .w_full()
                    .max_h(px(max_height))
                    .overflow_y_scroll()
                    .py(px(1.0))
                    .child(div().relative().w_full().min_w_0()
                        .left(px(section_shift * 5.)).opacity(1. - section_shift.abs() * 0.16)
                        .child(settings)))
                .child(forma_ui::scroll_hint(self.immersive.center_scroll(), palette).right(px(-9.))),
            );
        // One backdrop sample for the entire sheet. The active page follows
        // its workspace card, including the cover colours on smoked glass.
        let target = self.immersive.center_target();
        let material = self.surfaces.get(target);
        let mut finish = SurfaceMaterialConfig::new(material)
            .with_reduced_motion(self.reduced)
            .with_readability(if tab == 0 { 0.85 } else { 1. });
        if target == SurfaceTarget::Playback && material == SurfaceMaterial::AtmosphericSmoke {
            let [primary, secondary, _] = self.displayed_art_light();
            finish = finish.with_bloom_colors([primary, secondary]);
        }
        let sheet = GlassSheet::new("center-plate".into(), GlassTier::Sheet)
            .padding(14.)
            .material_config(finish)
            .reduced_motion(self.reduced)
            .label(crate::i18n::text("控制中心", "Control Center"))
            .animate(false)
            .backdrop(self.surface_backdrop(self.immersive.stage_visible()))
            .into_element(body, palette);
        let panel = div()
            .id("control-center")
            .absolute()
            .top(px(top))
            .right(px(12. - 18. * (1. - phase)))
            .w(px(width.max(1.0)))
            .opacity(phase)
            .occlude()
            .role(Role::Group)
            .aria_label(crate::i18n::text("控制中心", "Control Center"))
            .track_focus(&self.immersive.sheet_focus)
            .tab_group()
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| {
                cx.stop_propagation();
            })
            .on_click(|_, _, cx| {
                cx.stop_propagation();
            })
            .child(sheet)
            .when(!self.immersive.sheet_open, |p| {
                // While the sheet fades, a second click must not activate a
                // stale control in the outgoing page.
                p.child(div().absolute().inset_0().occlude())
            });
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
            div().absolute().inset_0()
                .bg(gpui::rgba(0x0a101800 | (phase * 38.) as u32))
                .child(panel).into_any_element()
        }
    }

    fn center_cover(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let (title, artist) = self.stage_metadata();
        let palette = self.center_palette();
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
                    .w_full().min_w_0().line_clamp(2).text_center()
                    .text_size(px(16.0)).line_height(px(21.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(
                div()
                    .w_full().min_w_0().truncate().text_center().text_size(px(12.0))
                    .text_color(rgb(palette.text_muted))
                    .child(artist),
            )
            .child(self.center_row("cover", cx).child(
                div().w_full().flex().items_center().justify_between().gap(px(10.)).mt(px(6.))
                .pt(px(12.))
                .child(div().min_w_0().flex_1().text_size(px(12.5)).text_color(rgb(palette.text))
                    .child(crate::i18n::text("在歌词舞台显示封面","Show cover art with lyrics")))
                .child(PillSwitch::new(
                    "center-show-cover".into(),
                    self.immersive.show_cover,
                    &self.focus.get("center.cover", cx),
                )
                .label(crate::i18n::text("在歌词舞台显示封面", "Show cover art with lyrics"))
                .reduced_motion(self.reduced)
                .on_toggle(|this: &mut Self, show, _, cx| {
                    this.immersive.show_cover = show;
                    cx.notify();
                })
                .into_element(palette, self.metrics(), cx)))
            )
            .into_any_element()
    }

    fn center_lyrics(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.center_palette();
        let metrics = self.metrics();
        let stepper = self.unified_scene_stepper(cx);
        div().w_full().flex().flex_col().gap(px(5.))
            .child(stepper)
            .child(self.center_row("lyric-sources", cx).px(px(10.))
                .child(self.render_lyric_source_controls(palette, metrics, cx)))
            .child(self.center_row("editors", cx).child(self.editor_shortcuts(cx)))
            .into_any_element()
    }

    fn cycle_repeat(&mut self, cx: &mut Context<Self>) {
        self.repeat = match self.repeat {
            RepeatMode::Off => RepeatMode::All,
            RepeatMode::All => RepeatMode::One,
            RepeatMode::One => RepeatMode::Off,
        };
        self.refresh_playback_successor();
        self.save_settings();
        cx.notify();
    }

    fn repeat_label(&self) -> &'static str {
        match self.repeat {
            RepeatMode::Off => crate::i18n::text("关闭循环", "Repeat off"),
            RepeatMode::All => crate::i18n::text("列表循环", "Repeat all"),
            RepeatMode::One => crate::i18n::text("单曲循环", "Repeat one"),
        }
    }

    fn center_controls(&mut self, show_track: bool, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.center_palette();
        let metrics = self.metrics();
        let (shortcuts, tiles) = self.center_shortcuts(width, cx);
        // Short windows have no track header. Keep its tools on the volume
        // row, so the two rows of shortcuts always share one column grid.
        let mixer = self.volume_slider("center.volume", cx);
        let volume = self.center_row("volume", cx);
        let volume = if show_track {
            volume.child(mixer)
        } else {
            volume.child(
                div().w_full().flex().items_center().gap(px(4.))
                    .child(div().flex_1().min_w_0().child(mixer))
                    .children(self.center_track_actions(palette, cx))
                    .child(self.interface_language_button(palette, cx)),
            )
        };
        let switch = PillSwitch::new(
            "center-transparent".into(),
            self.desktop_backdrop,
            &self.focus.get("center.transparent", cx),
        )
        .label(crate::i18n::text("播放页透明背景", "Transparent player background"))
        .reduced_motion(self.reduced)
        .on_toggle(|this: &mut Self, _, _, cx| this.toggle_desktop_backdrop(cx))
        .into_element(palette, metrics, cx);
        let lyrics_lock_switch = self.desktop_lyrics.is_some().then(|| {
            let sw = PillSwitch::new(
                "center-lyrics-lock".into(),
                self.desktop_lyrics_locked,
                &self.focus.get("center.lyrics_lock", cx),
            )
            .label(crate::i18n::text("桌面歌词鼠标穿透", "Click through desktop lyrics"))
            .reduced_motion(self.reduced)
            .on_toggle(|this: &mut Self, locked, _, cx| {
                this.set_desktop_lyrics_locked(locked, cx)
            })
            .into_element(palette, metrics, cx)
            .aria_keyshortcuts("Control+Shift+L");
            div()
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(10.))
                .text_size(px(12.5))
                .font_weight(FontWeight::MEDIUM)
                .child(div().min_w_0().flex_1()
                    .child(crate::i18n::text("桌面歌词鼠标穿透", "Click through desktop lyrics")))
                .child(sw)
        });
        let appearance = Tabs::new(
            "center-theme-tabs".into(),
            vec![crate::i18n::text("默认", "Default").into(), crate::i18n::text("封面主题", "Artwork").into(), crate::i18n::text("自定义", "Custom").into()],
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
            if self.theme_light { crate::i18n::text("暗色", "Dark") } else { crate::i18n::text("亮色", "Light") },
        )
        .with_icon(icon(IconKind::Appearance), 15.)
        .square(width < 344.)
        .variant(ButtonVariant::Ghost)
        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
            this.theme_light = !this.theme_light;
            this.save_settings();
            cx.notify();
        }))
        .into_animated_element(palette, metrics,self.reduced);
        let colors = [
            (0x447ac3, crate::i18n::text("海蓝", "Ocean")),
            (0x2c8a76, crate::i18n::text("松绿", "Pine")),
            (0xc67445, crate::i18n::text("琥珀", "Amber")),
            (0x9767b5, crate::i18n::text("黛紫", "Violet")),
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
            vec![crate::i18n::text("主画布", "Workspace").into(), crate::i18n::text("沉浸舞台", "Immersive").into()],
            usize::from(self.immersive.enabled),
            &self.focus.get("center.mode", cx),
            |this: &mut Self, index, window, cx| {
                this.set_immersive(index == 1, window, cx);
                this.save_settings();
            },
        )
        .variant(TabsVariant::Segmented)
        .reduced_motion(self.reduced)
        .into_element(palette, metrics, cx);
        let toggles = div()
            .w_full()
            .flex_none()
            .px(px(10.0))
            .py(px(5.0))
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(10.))
                    .text_size(px(12.5))
                    .font_weight(FontWeight::MEDIUM)
                    .child(div().min_w_0().flex_1()
                        .child(crate::i18n::text("播放页透明背景", "Transparent player background")))
                    .child(switch),
            )
            .children(lyrics_lock_switch);
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(if show_track { 8. } else { 4. }))
            .child(volume)
            .child(self.center_row("shortcuts", cx).child(shortcuts))
            .child(self.center_row("tiles", cx).child(tiles.flex_none()))
            .child(self.center_row("listening", cx).child(self.listening_panel(cx)))
            .child(self.center_row("editors", cx).child(self.editor_shortcuts(cx)))
            .child(self.center_row("mode", cx).child(mode_tabs))
            .child(self.unified_scene_stepper(cx))
            .child(self.center_row("switches", cx).child(toggles))
            .child(self.center_row("theme", cx).child(
                div()
                    .flex()
                    .w_full()
                    .flex_none()
                    .gap(px(6.0))
                    .items_center()
                    .child(div().flex_1().min_w_0().child(appearance))
                    .child(lights),
            ))
            .when(self.immersive.theme == StageTheme::Custom, |body| {
                // Keep equal keys on a narrow window instead of leaving an
                // isolated long colour name at the end of the row.
                let columns = if crate::i18n::wide() && width < 352. { 2. } else { 4. };
                body.child(self.center_row("accent", cx).child(
                    ChipGroup::new("center-accent".into(), crate::i18n::text("自定义强调色", "Accent color"), Vec::from(custom))
                        .selection(ChipSelection::Single)
                        .segmented(true)
                        .key_size((width / columns).floor(), 32.)
                        .into_animated_element(palette, metrics,self.reduced),
                ))
            })
            .into_any_element()
    }

    fn toggle_stage_picker(&mut self, item: usize, cx: &mut Context<Self>) {
        self.immersive.picker = (self.immersive.picker != Some(item)).then_some(item);
        self.immersive.gallery.retarget(if self.immersive.picker==Some(0){1.}else{0.});
        cx.notify();
    }

    /// Unified 1-to-1 curated stage scene & lyric style picker: each lyric engine
    /// automatically brings its art-directed companion backdrop and contextual tweaks.
    pub(crate) fn writing_choices(&self,cx:&mut Context<Self>)->Vec<Chip>{
        let style=self.lyric_style;
        let selected=self.writing.get(style);
        crate::lyric_ink::Reveal::ALL.into_iter().map(|mode| {
            let choice = Chip::new(mode.label(), selected == mode, cx.listener(move |this, _: &ClickEvent, _, cx| {
                if this.lyric_style == style && this.writing.get(style) != mode {
                    this.writing.set(style, mode);
                    this.save_settings();
                    cx.notify();
                }
            }));
            #[cfg(all(windows, test))]
            let choice = crate::hub::native_preview::writing::track(choice, mode);
            choice
        }).collect()
    }

    fn unified_scene_stepper(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.center_palette();
        let metrics = self.metrics();
        let curated = LyricStyle::CURATED;
        let index = curated
            .iter()
            .position(|style| *style == self.lyric_style)
            .unwrap_or(0);
        let expanded = self.immersive.picker == Some(0);
        let is_nebbia = self.lyric_style == LyricStyle::Nebbia;
        let generation = self.playback_generation;

        let option_row = |title: &'static str, group: gpui::Stateful<Div>, cx: &mut Context<Self>| {
            self.center_row(title, cx).child(div()
                .w_full()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(6.))
                .child(div().flex_none().text_size(px(12.5))
                    .text_color(rgb(palette.text).opacity(0.85)).child(title))
                .child(group.min_w_0().max_w_full().ml_auto()))
        };

        let options = self.focus.get("cc.scene-options", cx);
        let mut chips = div().track_focus(&options).w_full().min_w_0().flex().flex_col().gap(px(10.));
        let gallery=if self.reduced{if expanded{1.}else{0.}}else{self.immersive.gallery.value()};
        if gallery>0.001 || expanded{
            chips=chips.child(self.scene_gallery(gallery,cx));
        }
        let row = |id: &'static str, title: &'static str, choices: Vec<Chip>, cx: &mut Context<Self>| {
            option_row(title, ChipGroup::new(id.into(), title, choices)
                .selection(ChipSelection::Single)
                .compact(true).segmented(true)
                .align_end(true)
                .into_animated_element(palette, metrics, self.reduced), cx)
        };
        let pinned = self.track_visual.pinned();
        let auto = self.auto_scene.enabled;
        let local_auto = auto && self.lyric_sources.local;
        let preview = self.auto_scene.previewing();
        let auto_title = crate::i18n::text("自动演出匹配", "Match scenes to tracks");
        let auto_switch=PillSwitch::new("scene-auto".into(),auto,&self.focus.get("center.scene.auto",cx))
            .label(auto_title)
            .reduced_motion(self.reduced)
            .on_toggle(move |s:&mut AppState, enabled,_,cx|{
                if s.playback_generation==generation && s.auto_scene.enabled!=enabled {s.set_auto_scene(enabled,cx);}
            }).into_element(palette,metrics,cx);
        chips=chips.child(self.center_row("scene-auto", cx).child(
            div().w_full().flex().items_center().justify_between().gap(px(8.))
            .child(div().min_w_0().flex_1().text_color(rgb(palette.text).opacity(0.85)).text_size(px(12.5)).child(auto_title))
            .child(auto_switch)));
        let note = |message: String| div()
            .text_size(px(11.5))
            .text_color(rgb(palette.glass_text_muted()))
            .child(message);
        if self.clips.scene_for(generation).is_some() {
            chips = chips.child(note(crate::i18n::text("正在预览片段演出，选择「用于本曲」可保存到这首歌", "Previewing a clip. Choose “Use for track” to save its scene.").into()));
        } else if pinned {
            if auto {
                chips = chips.child(note(crate::i18n::text("优先使用这首歌已保存的场景", "This track’s saved scene takes priority.").into()));
            }
        } else if !self.lyric_sources.local {
            if auto {
                chips = chips.child(note(crate::i18n::text("仅匹配本地歌曲，当前沿用全局场景", "Auto match is for local tracks. Using the default scene.").into()));
            }
        } else if auto || preview || expanded {
            let pick = self.scene_suggestion();
            let matched = self.auto_scene.matched;
            let action = if preview {
                Some(crate::i18n::text("结束预览", "End preview"))
            } else if let Some(pick) = pick.filter(|s| !auto || Some(s.style) != matched.map(|m| m.style)) {
                let prefix = if auto { crate::i18n::text("下次播放推荐", "Next play · ") } else { crate::i18n::text("推荐", "Suggested · ") };
                chips = chips.child(note(format!("{prefix}{} · {}", pick.style.name_zh(), pick.reason())));
                Some(crate::i18n::text("预览推荐", "Preview"))
            } else {
                if let Some(active) = matched {
                    chips = chips.child(note(format!("{} · {}", active.style.name_zh(), active.reason())));
                } else if auto {
                    chips = chips.child(note(crate::i18n::text("声音分析不足，沿用全局场景", "Not enough audio data. Using the default scene.").into()));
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
                    crate::i18n::text("本次播放", "This time"),
                    ChipGroup::new("scene-preview".into(), crate::i18n::text("本次播放", "This time"), vec![button])
                        .compact(true).segmented(true)
                        .align_end(true)
                        .into_animated_element(palette, metrics, self.reduced),
                    cx,
                ));
            }
        }
        if self.lyric_sources.key.is_some() {
            use crate::state::track_visual::Intensity;
            let clip_scene = self.clips.scene_for(generation).is_some();
            let scope_label = match (pinned, local_auto, preview) {
                _ if clip_scene => crate::i18n::text("退出片段场景", "Exit clip"),
                (true, true, _) => crate::i18n::text("恢复自动", "Use auto"),
                (true, false, _) => crate::i18n::text("恢复全局", "Use default"),
                (_, _, true) => crate::i18n::text("仅预览", "Preview"),
                (_, true, _) => crate::i18n::text("自动", "Auto"),
                _ => crate::i18n::text("全局", "Default"),
            };
            let scope = [
                Chip::new(scope_label, !pinned && !clip_scene,
                    cx.listener(move |this, _: &ClickEvent, _, cx| {
                        if this.playback_generation == generation && (this.track_visual.pinned() || this.clips.scene_for(generation).is_some()) {
                            this.save_track_scene(None, cx);
                        }
                    })),
                Chip::new(if clip_scene { crate::i18n::text("用于本曲", "Use for track") } else { crate::i18n::text("仅这首", "This track") }, pinned && !clip_scene, cx.listener(move |this, _: &ClickEvent, _, cx| {
                    if this.playback_generation == generation {
                        this.pin_track_scene(cx);
                    }
                })),
            ];
            chips = chips.child(row("scene-scope", crate::i18n::text("场景范围", "Apply to"), scope.into(), cx));
            if pinned && self.lyric_style.has_performance() {
                let visual = self.track_visual.active();
                let levels = [
                    (Intensity::Static, crate::i18n::text("静态", "Still")),
                    (Intensity::Gentle, crate::i18n::text("轻柔", "Gentle")),
                    (Intensity::Standard, crate::i18n::text("标准", "Standard")),
                ].map(|(level, label)| {
                    Chip::new(label, visual.intensity == level, cx.listener(move |this, _: &ClickEvent, _, cx| {
                        if this.playback_generation == generation {
                            let mut next = this.track_visual.active();
                            next.intensity = level;
                            this.set_performance(next, cx);
                        }
                    }))
                });
                let versions = [(1, crate::i18n::text("原版", "Original")), (2, crate::i18n::text("变奏", "Variation"))].map(|(version, label)| {
                    Chip::new(label, visual.version == version, cx.listener(move |this, _: &ClickEvent, _, cx| {
                        if this.playback_generation == generation {
                            let mut next = this.track_visual.active();
                            next.version = version;
                            this.set_performance(next, cx);
                        }
                    }))
                });
                chips = chips
                    .child(row("scene-motion", crate::i18n::text("动效强度", "Motion"), levels.into(), cx))
                    .child(row("scene-version", crate::i18n::text("编排版本", "Arrangement"), versions.into(), cx));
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
                crate::i18n::text("字体", "Typeface"),
                ChipGroup::new("scene-typography".into(), crate::i18n::text("当前主题的歌词字体", "Lyric typeface"), Vec::from(faces))
                    .selection(ChipSelection::Single)
                    .compact(true).segmented(true)
                    .align_end(true)
                    .into_animated_element(palette, metrics, self.reduced),
                cx,
            ));
        }
        if self.lyric_style == LyricStyle::Mad && self.lyric_sources.key.is_some() {
            chips = chips.child(self.center_row("mad", cx).child(self.mad_element_picker(cx)));
        }
        if is_nebbia {
            let window_views = [
                (StageBackdropMode::NebbiaNight, crate::i18n::text("雨夜街景", "Rainy night")),
                (StageBackdropMode::NebbiaCover, crate::i18n::text("封面雾窗", "Cover art")),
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
            let fog_speeds = [(6.0, crate::i18n::text("快速", "Fast")), (8.0, crate::i18n::text("标准", "Standard")), (9.5, crate::i18n::text("慢慢起雾", "Slow"))].map(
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
                crate::i18n::text("窗外景致", "Window view"),
                ChipGroup::new("nebbia-view".into(), crate::i18n::text("窗外景致", "Window view"), Vec::from(window_views))
                    .selection(ChipSelection::Single)
                    .compact(true).segmented(true)
                    .align_end(true)
                    .into_animated_element(palette, metrics, self.reduced),
                cx,
            ));
            if expanded {
                chips = chips.child(option_row(
                    crate::i18n::text("起雾速度", "Fog return"),
                    ChipGroup::new("fog-speed".into(), crate::i18n::text("起雾速度", "Fog return"), Vec::from(fog_speeds))
                        .selection(ChipSelection::Single)
                        .compact(true).segmented(true)
                        .align_end(true)
                        .into_animated_element(palette, metrics, self.reduced),
                    cx,
                ));
            }
        }
        if self.lyric_style.is_writing(){
            chips=chips.child(option_row(crate::i18n::text("显字方式", "Reveal"),
                ChipGroup::new("scene-ink".into(),crate::i18n::text("显字方式", "Reveal"),self.writing_choices(cx))
                    .selection(ChipSelection::Single).compact(true).segmented(true).align_end(true)
                    .into_animated_element(palette,metrics,self.reduced),
                cx,
            ));
        }
        chips = chips.child(option_row(
            crate::i18n::text("歌词显示", "Lyrics"),
            self.lyric_switches(div(), cx),
            cx,
        ));

        let stepper = StepperPreviewRow::new(
            "center-unified-scene".into(),
            crate::i18n::text("沉浸场景", "Scene"),
            self.scenes.active_name(self.stage_backdrop_mode)
                .unwrap_or_else(|| self.lyric_style.scene_label_zh()),
        )
        .preview_with_relief(|ink| scene_sample(self.lyric_style, false, palette.text, palette, ink))
        .picker(
            expanded,
            cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_stage_picker(0, cx)),
        )
        .picker_progress(gallery)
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
        .into_element(palette, metrics);
        self.settings_focus_region("center", "scene", Some((options, 63.)), cx)
            .child(stepper).into_any_element()
    }

    fn center_quality(&mut self, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.center_palette();
        let metrics = self.metrics();
        let subtab = self.immersive.quality_subtab.min(2);
        let subtabs = Tabs::new(
            "center-quality-subtabs".into(),
            vec![crate::i18n::text("仪表与链路", "Signal path").into(), crate::i18n::text("DSP 调音", "DSP").into(), crate::i18n::text("设备与输出", "Output").into()],
            subtab,
            &self.focus.get("center.quality.subtabs", cx),
            |this: &mut Self, idx, _, cx| {
                this.cancel_eq_drag();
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
        let details_btn = Button::new("center-output-details".into(), crate::i18n::text("详情", "Details"))
            .variant(ButtonVariant::Ghost)
            .focus(&trigger)
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.overlay.update(cx, |overlay, cx| overlay.open(&trigger, cx));
                this.dialog_focus_pending = true;
                cx.notify();
            }))
            .into_animated_element(palette, metrics,self.reduced);

        let body = match subtab {
            0 => {
                let rg = self
                    .current_track()
                    .map(forma_library::Track::replay_gain)
                    .unwrap_or_default();
                let dsp_status = self.dsp.summary(rg);
                let dsp_active = self.dsp.is_active(rg) && !self.snap.dsd_dop;
                let tune_btn = Button::new("center-dsp-goto".into(), crate::i18n::text("去调音", "Open DSP"))
                    .variant(ButtonVariant::Tinted)
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.immersive.quality_subtab = 1;
                        this.focus.get("center.quality.subtabs", cx).focus(window, cx);
                        cx.notify();
                    }))
                    .into_animated_element(palette, metrics,self.reduced);
                let dsp_shortcut = div()
                    .w_full()
                    .px(px(10.0))
                    .py(px(6.0))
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
                            .child(div()
                                .text_size(px(12.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(if dsp_active { palette.accent } else { palette.text }))
                                .child(crate::i18n::text("64-bit DSP 状态", "64-bit DSP")))
                            .child(
                                div()
                                    .line_clamp(2)
                                    .text_size(px(11.5))
                                    .line_height(px(16.))
                                    .text_color(rgb(palette.text_muted))
                                    .child(if self.snap.dsd_dop {
                                        crate::i18n::text("DoP v1.1 直通中（自动旁路软件 DSP）", "DoP v1.1 passthrough · DSP bypassed").to_owned()
                                    } else {
                                        dsp_status
                                    }),
                            ),
                    )
                    .child(tune_btn.flex_none().px(px(8.)));
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(self.center_row("signal-path", cx)
                        .child(self.render_signal_path(Some(details_btn.into_any_element()))))
                    .child(self.render_hifi_meters(width))
                    .child(self.center_row("dsp-shortcut", cx).child(dsp_shortcut))
                    .into_any_element()
            }
            1 => self.render_dsp_controls("cc", width, cx),
            _ => {
                let qualities = crate::hub::online_qualities().map(|(choice, label)| {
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
                let available = width - 20.;
                let columns = if available < (if crate::i18n::wide() { 370. } else { 280. }) {
                    3.
                } else {
                    5.
                };
                let quality_group =
                    ChipGroup::new("center-quality".into(), crate::i18n::text("在线音质", "Streaming quality"), Vec::from(qualities))
                        .selection(ChipSelection::Single)
                        .segmented(true)
                        .key_size((available / columns).floor(), 32.)
                        .into_animated_element(palette, metrics,self.reduced);
                let out_card = div()
                    .w_full()
                    .px(px(10.0))
                    .py(px(6.0))
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(palette.text))
                            .child(crate::i18n::text("本地音频输出设备", "Audio output device")),
                    )
                    .child(self.render_output_settings("cc", width - 20., details_btn, cx));
                let online_card = div()
                    .w_full()
                    .px(px(10.0))
                    .py(px(6.0))
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(palette.text))
                            .child(crate::i18n::text("在线流媒体首选音质", "Preferred streaming quality")),
                    )
                    .child(quality_group);
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(out_card)
                    .child(self.center_row("streaming", cx).child(online_card))
                    .into_any_element()
            }
        };

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(self.center_row("quality-tabs", cx).child(subtabs))
            .child(self.center_row("audio-settings", cx).child(
                Button::new("center:all-output".into(),crate::i18n::text("打开完整音频设置", "Audio settings"))
                .leading_icon(icon(IconKind::Settings),13.)
                .variant(ButtonVariant::Tinted)
                .on_click(cx.listener(|s,_,w,cx|s.open_sound_preferences(w,cx)))
                .into_animated_element(palette,metrics,self.reduced)))
            .child(body)
            .into_any_element()
    }

    fn center_queue(&mut self, available: f32, cx: &mut Context<Self>) -> AnyElement {
        use crate::hub::{QAction, TRACK_ROW_HEIGHT};
        let online = !self.online_queue.is_empty();
        let start = if online { self.online_queue_pos + 1 } else { self.selected.map_or(0, |i| i + 1) };
        let source_count = if self.itinerary.scoped { 0 } else if online { self.online_queue.len() } else { self.tracks.len() };
        let manual_count = self.manual_queue.len();
        let count = manual_count + source_count.saturating_sub(start);
        let panel = div().flex().flex_col().w_full().gap(px(6.))
            .child(self.center_row("saved-queues", cx).child(self.queue_manager_on("center", cx)));
        if count == 0 {
            return panel.child(div().py(px(14.0)).text_color(rgb(self.palette().glass_text_muted()))
                .child(crate::i18n::text("暂无待播曲目", "Your queue is empty"))).into_any_element();
        }
        let height = (available - 12.).clamp(TRACK_ROW_HEIGHT, 430.);
        panel.child(self.center_row("queue", cx).child(gpui::uniform_list("center-queue-list", count,
            cx.processor(move |this, rows: std::ops::Range<usize>, _, cx| {
                rows.filter_map(|row| {
                    if let Some(entry) = this.manual_queue.get(row) {
                        let (title, artist) = match &entry.track {
                            QueueTrack::Local(path, cue_start) => this.find_local_track(path, *cue_start)
                                .and_then(|i| this.tracks.get(i).map(|t| {
                                    let detail = this.radio_reason(i).unwrap_or(&t.artist);
                                    (t.title.clone(), detail.to_owned())
                                }))
                                .unwrap_or_else(|| (crate::i18n::text("曲目不可用", "Track unavailable").to_owned(), String::new())),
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
            .w_full().h(px((count as f32 * TRACK_ROW_HEIGHT).min(height)))))
            .into_any_element()
    }
}

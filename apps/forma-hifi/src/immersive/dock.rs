use super::*;
use forma_ui::{ControlFeedback, ReliefKind, ReliefMotion, TimedTransition};
use gpui::{Stateful, linear_color_stop, linear_gradient};
mod ink;
use ink::{Mark, Pose, glyph};

pub(super) const ROW: f32 = 72.;
const KEYS: f32 = 40.;
const MAX_WIDTH: f32 = 1292.;
#[cfg(test)]
const CENTER: f32 = DOCK_BOTTOM + ROW - KEYS * 0.5;

// Keep the moving sleeve clipped inside its original slot. The soft cast
// belongs outside that clip, while the bevel belongs on top of the artwork.
pub(super) fn cover_legend(
    art: Div,
    palette: ControlPalette,
    radius: f32,
    motion: ReliefMotion,
) -> Div {
    let dark = palette.is_dark();
    let shadow = rgb(if dark { 0x030407 } else { 0x332619 });
    let cast = motion.clone();
    let under = gpui::canvas(
        |_, _, _| (),
        move |b, _, w, _| {
            let pose = cast.pose();
            let reach = if pose.reduced {
                1.
            } else {
                1. + 0.28 * pose.hover - 0.78 * pose.press
            };
            let alpha = (if dark { 0.53 } else { 0.32 }) * (1. - 0.68 * pose.press);
            forma_ui::paint_squircle_shadow(
                w,
                b,
                radius,
                forma_ui::CONTINUOUS_RECT_SMOOTHNESS,
                &[BoxShadow::new(
                    px(0.68 * reach),
                    px(1.33 * reach),
                    shadow.opacity(alpha).into(),
                )
                .blur_radius(px(1.4 + 1.1 * reach))
                .spread_radius(px(-0.35))],
            );
        },
    )
    .absolute()
    .inset_0();
    let over = gpui::canvas(
        |_, _, _| (),
        move |b, _, w, _| {
            let pose = motion.pose();
            let light = rgb(0xfffdf8);
            let upper = light
                .blend(shadow.opacity(pose.press))
                .opacity(0.46 + 0.16 * pose.hover);
            let lower = shadow.blend(light.opacity(pose.press)).opacity(0.22);
            w.paint_inset_shadows(
                b,
                gpui::Corners::all(px(radius)),
                &[
                    BoxShadow::new(px(0.57), px(0.85), upper.into())
                        .blur_radius(px(1.5))
                        .inset(),
                    BoxShadow::new(px(-0.4), px(-0.73), lower.into())
                        .blur_radius(px(1.25))
                        .inset(),
                ],
            );
        },
    )
    .absolute()
    .inset_0();
    div()
        .relative()
        .size_full()
        .child(under)
        .child(art)
        .child(over)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum DockDisplay {
    #[default]
    Fixed,
    AutoLine,
}

impl DockDisplay {
    pub(crate) const ALL: [Self; 2] = [Self::Fixed, Self::AutoLine];
    pub(crate) fn parse(id: &str) -> Self {
        // Both legacy "always" and "smart" now use the fixed two-row layout.
        match id {
            "auto" => Self::AutoLine,
            _ => Self::Fixed,
        }
    }
    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::Fixed => "smart",
            Self::AutoLine => "auto",
        }
    }
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Fixed => crate::i18n::text("固定两排", "Two rows"),
            Self::AutoLine => crate::i18n::text("自动收线", "Auto-hide"),
        }
    }
    pub(crate) fn description(self) -> &'static str {
        match self {
            Self::Fixed => crate::i18n::text("上排控制播放，下排显示进度。沉浸时静置 3 秒只保留进度线。", "Controls above the timeline. In immersive mode only the timeline stays visible after 3 seconds."),
            Self::AutoLine => crate::i18n::text("静置 3 秒后只保留进度线。移到窗口底部可唤醒播放控制。", "Hide controls after 3 seconds. Move to the bottom of the window to bring them back."),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Activity {
    Idle,
    Loading,
    Buffering,
}

#[derive(Default)]
pub(super) struct DockState {
    busy: TimedTransition,
    shortening: TimedTransition,
    deadline: Option<Instant>,
    on_line: bool,
    on_volume: bool,
    emphasis: TimedTransition,
    pressure: TimedTransition,
    loading: TimedTransition,
    search: TimedTransition,
    liked: TimedTransition,
    mute: TimedTransition,
    stage: TimedTransition,
    phase: f32,
    impulse: Option<(Mark, f32)>,
}

#[derive(Clone, Copy)]
struct Layout {
    width: f32,
    target: f32,
    track: f32,
    download: bool,
    mini: bool,
    after_meter: f32,
    meter: f32,
    labels: f32,
    lane: f32,
    compact: bool,
    wide: bool,
}

impl Layout {
    // The two side banks can never displace the central transport.
    fn new(view: f32, online: bool, mini_available: bool) -> Self {
        let width = (view - 24.).clamp(1., MAX_WIDTH);
        let wide = width >= 880.;
        let compact = width < 588.;
        let mini = mini_available && !compact;
        let after_meter = if compact {
            1.
        } else if mini {
            5.
        } else {
            4.
        };
        let right_slots = 1. + after_meter;
        // Reserve the volume slider and its gap before sizing the side buttons.
        let target = if wide {
            44.
        } else if !compact && width >= 38. * (3. + 2. * right_slots) + 2. * (36. + 4.) {
            38.
        } else if width >= 370. {
            34.
        } else {
            30.
        };
        let wing = (width - target * if wide { 5. } else { 3. }) * 0.5;
        let meter = (width * 0.16)
            .min(108.)
            .min(wing - right_slots * target - 4.)
            .max(36.);
        let download = online && !compact;
        let actions = if compact {
            0.
        } else if download {
            2.
        } else {
            1.
        };
        let track = (wing - actions * target - 4.).clamp(0., 232.);
        let labels = if compact { 0. } else { 52. };
        Self {
            width,
            target,
            track,
            download,
            mini,
            after_meter,
            meter,
            labels,
            lane: width - 2. * labels,
            compact,
            wide,
        }
    }
}

impl DockState {
    fn excite(&mut self, mark: Mark) {
        self.impulse = Some((mark, 0.))
    }
    fn pose(&self, mark: Mark) -> Pose {
        let pulse = self
            .impulse
            .filter(|(m, _)| *m == mark)
            .map_or(0., |(_, t)| {
                let x = t * std::f32::consts::PI;
                if matches!(mark, Mark::Next | Mark::Previous) {
                    x.sin() * (t * 4. - 1.).min(1.)
                } else {
                    x.sin()
                }
            });
        Pose {
            pulse,
            phase: self.phase,
            busy: self.busy.value(),
            ..Default::default()
        }
    }
    pub(super) fn wake(&mut self, now: Instant) {
        self.deadline = Some(now + IDLE);
    }
    fn step(
        &mut self,
        dt: f32,
        reduced: bool,
        fold: bool,
        seeking: bool,
        activity: Activity,
        search: bool,
    ) -> bool {
        let mut moving = false;
        if seeking {
            self.shortening.hold()
        } else {
            moving |= self.shortening.step(fold, 0.27, dt, reduced);
        }
        let loading = activity == Activity::Loading;
        moving |= self
            .busy
            .step(activity != Activity::Idle, 0.24, dt, reduced);
        moving |= self
            .emphasis
            .step(self.on_line && !loading && !fold, 0.12, dt, reduced);
        moving |= self.pressure.step(seeking, 0.1, dt, reduced);
        moving |= self.loading.step(loading, 0.16, dt, reduced);
        moving |= self.search.step(search, 0.16, dt, reduced);
        if !reduced && (self.busy.value() > 0. || self.search.value() > 0.) {
            // All sine terms return to the same phase after 100 cycles.
            self.phase = (self.phase + dt * 4.7) % (100. * std::f32::consts::TAU);
            moving = true;
        }
        if let Some((_, t)) = &mut self.impulse {
            *t += dt / 0.24;
            if reduced || *t >= 1. {
                self.impulse = None;
            } else {
                moving = true;
            }
        }
        moving
    }
}

impl AppState {
    pub(crate) fn set_dock_display(&mut self, display: DockDisplay) {
        self.dock_display = display;
        self.immersive.dock.wake(Instant::now());
    }
    pub(crate) fn hub_bottom_inset(&self) -> f32 {
        LINE_CLEARANCE
    }
    pub(crate) fn over_seek_bar(&self) -> bool {
        self.immersive.dock.on_line
    }
    pub(crate) fn dock_pointer_moved(
        &mut self,
        event: &gpui::MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let bottom = f32::from(window.viewport_size().height - event.position.y);
        let mut redraw = self.immersive.wake();
        if (self.immersive.enabled || self.dock_display == DockDisplay::AutoLine)
            && bottom <= LINE_CLEARANCE + 8.
        {
            let dock = &mut self.immersive.dock;
            let now = Instant::now();
            redraw |= dock.deadline.is_none_or(|d| d <= now);
            dock.wake(now);
        }
        if redraw {
            cx.notify()
        }
    }
    pub(super) fn dock_liked(&self) -> Option<bool> {
        if let Some(now) = &self.now_online {
            return now
                .id
                .as_ref()
                .map(|id| self.saved_song(now.provider.as_deref(), id));
        }
        self.selected.map(|i| self.is_local_track_favorite(i))
    }

    pub(crate) fn tick_dock(
        &mut self,
        now: Instant,
        dt: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let seeking = self.full_seek_preview.get().is_some();
        // The stream monitor already debounces shortages for 160 ms. Only
        // the first load owns the timeline and changes play into cancel.
        let activity = if self.pending_online.is_some() {
            Activity::Loading
        } else if self.online_buffering && self.snap.playing {
            Activity::Buffering
        } else {
            Activity::Idle
        };
        let loading = activity == Activity::Loading;
        let search = self.search_open
            && !self.search.trim().is_empty()
            && (self.search_loading || self.local_search_pending());
        let liked = self.dock_liked().unwrap_or(false);
        let pinned = self.immersive.sheet_open
            || self.volume_drag.get()
            || self.immersive.dock.on_volume
            || seeking
            || activity != Activity::Idle
            || (window.last_input_was_keyboard()
                && (self.immersive.dock_focus().contains_focused(window, cx)
                    || self.immersive.tools_focus.contains_focused(window, cx)));
        let stage = &mut self.immersive;
        if pinned {
            stage.last_pointer = now;
        }
        let dock = &mut stage.dock;
        let mut deadline = None;
        let auto = stage.enabled || self.dock_display == DockDisplay::AutoLine;
        if auto {
            if pinned || dock.deadline.is_none() {
                dock.wake(now);
            }
            deadline = dock.deadline.filter(|at| *at > now);
        } else {
            dock.deadline = None;
        }
        let fold = auto && deadline.is_none();
        if fold || loading {
            self.seek_ui.inspector.clear();
        }
        let idle_at = stage.last_pointer + IDLE;
        stage.idle = stage.enabled && now >= idle_at;
        if stage.enabled && !stage.idle && !pinned {
            deadline = Some(deadline.map_or(idle_at, |at| at.min(idle_at)));
        }
        if let Some(at) = deadline {
            if stage
                .idle_timer
                .as_ref()
                .is_none_or(|(scheduled, _)| *scheduled > at)
            {
                let task = cx.spawn(async move |state, cx| {
                    cx.background_executor()
                        .timer(at.saturating_duration_since(Instant::now()))
                        .await;
                    let _ = state.update(cx, |s, cx| {
                        s.immersive.idle_timer = None;
                        cx.notify()
                    });
                });
                stage.idle_timer = Some((at, task));
            }
        } else {
            stage.idle_timer = None;
        }
        let reduced = self.reduced;
        dock.step(dt, reduced, fold, seeking, activity, search)
            | dock.liked.step(liked, 0.19, dt, reduced)
            | dock.mute.step(self.snap.volume <= 0.001, 0.15, dt, reduced)
            | dock.stage.step(stage.enabled, 0.2, dt, reduced)
    }
    pub(crate) fn search_activity(&self) -> (f32, f32) {
        let dock = &self.immersive.dock;
        (dock.search.value(), dock.phase)
    }
    fn dock_action(&mut self, mark: Mark, w: &mut Window, cx: &mut Context<Self>) {
        use Mark::*;
        if self.search_open && matches!(mark, Lyrics | Queue | Center | Stage) {
            self.close_search(cx);
        }
        let dock = &mut self.immersive.dock;
        dock.wake(Instant::now());
        if !self.reduced {
            dock.excite(mark);
        }
        match mark {
            Play | Retry => self.toggle_play_in(false, cx),
            Previous => self.step_playback(-1, cx),
            Next => self.step_playback(1, cx),
            Like => self.toggle_like_current(cx),
            Download => self.download_current_online(cx),
            Mute => self.toggle_mute(cx),
            Shuffle => self.toggle_shuffle(cx),
            Repeat => self.cycle_repeat(cx),
            Lyrics => {
                self.close_control_center(cx);
                self.toggle_player_lyrics(cx);
            }
            Queue | Center => {
                let tab = if mark == Queue { 3 } else { 2 };
                let toggle = !self.immersive.sheet_open || self.immersive.sheet_tab == tab;
                self.cancel_eq_drag();
                self.immersive.sheet_tab = tab;
                self.immersive.picker = None;
                if toggle {
                    self.toggle_control_center(w, cx);
                } else {
                    self.immersive.sheet_focus.focus(w, cx);
                }
            }
            #[cfg(windows)]
            Mini => {
                if self.search_open {
                    self.close_search(cx);
                }
                self.close_control_center(cx);
                crate::desktop::toggle_mini(w, cx);
            }
            Stage => self.set_immersive(!self.immersive.enabled, w, cx),
        }
        cx.notify();
    }

    pub(super) fn speaker_pose(&self) -> (f32, f32) {
        // The command sets volume to zero immediately. Keep the prior arc
        // length while the mute key folds that arc into the cross.
        let level = self.muted_volume.unwrap_or(self.snap.volume);
        (level, self.immersive.dock.mute.value())
    }

    fn dock_button(
        &self,
        mark: Mark,
        p: ControlPalette,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        use Mark::*;
        let d = &self.immersive.dock;
        let mut pose = d.pose(mark);
        let pending = self.pending_online.is_some();
        let (id, name, active, enabled) = match mark {
            Play => {
                pose.mix = self.play_motion.button.value();
                (
                    "dock-play",
                    if pending {
                        crate::i18n::text("取消加载", "Cancel loading")
                    } else if self.online_buffering && self.snap.playing {
                        crate::i18n::text("正在缓冲，点击暂停", "Buffering, click to pause")
                    } else if self.snap.playing {
                        crate::i18n::text("暂停", "Pause")
                    } else {
                        crate::i18n::text("播放", "Play")
                    },
                    false,
                    pending
                        || !self.tracks.is_empty()
                        || !self.online_queue.is_empty()
                        || !self.manual_queue.is_empty()
                        || self.now_online.is_some(),
                )
            }
            Retry => ("dock-play", crate::i18n::text("加载失败，重试", "Couldn’t load. Retry"), false, true),
            Previous => ("dock-prev", crate::i18n::text("上一首", "Previous track"), false, self.can_step_playback(-1)),
            Next => ("dock-next", crate::i18n::text("下一首", "Next track"), false, self.can_step_playback(1)),
            Mute => {
                (pose.volume, pose.mix) = self.speaker_pose();
                (
                    "dock-mute",
                    if self.snap.volume > 0.001 {
                        crate::i18n::text("静音", "Mute")
                    } else {
                        crate::i18n::text("恢复音量", "Unmute")
                    },
                    self.snap.volume <= 0.001,
                    true,
                )
            }
            Download => ("dock-download-track", crate::i18n::text("下载当前单曲", "Download track"), false, true),
            Like => {
                pose.mix = d.liked.value();
                let liked = self.dock_liked();
                (
                    "dock-like",
                    if liked == Some(true) {
                        crate::i18n::text("取消喜欢", "Unlike")
                    } else {
                        crate::i18n::text("喜欢", "Like")
                    },
                    liked == Some(true),
                    liked.is_some(),
                )
            }
            Lyrics => (
                "dock-lyrics",
                if self.player_showing_lyrics() {
                    crate::i18n::text("显示封面", "Show artwork")
                } else {
                    crate::i18n::text("显示歌词", "Show lyrics")
                },
                self.player_showing_lyrics(),
                true,
            ),
            Queue => (
                "dock-queue",
                crate::i18n::text("播放队列", "Queue"),
                self.immersive.sheet_open && self.immersive.sheet_tab == 3,
                true,
            ),
            Shuffle => (
                "dock-shuffle",
                if self.shuffle {
                    crate::i18n::text("关闭随机播放", "Turn off shuffle")
                } else {
                    crate::i18n::text("随机播放", "Shuffle")
                },
                self.shuffle,
                true,
            ),
            Repeat => {
                pose.one = self.repeat == RepeatMode::One;
                (
                    "dock-repeat",
                    self.repeat_label(),
                    self.repeat != RepeatMode::Off,
                    true,
                )
            }
            #[cfg(windows)]
            Mini => ("dock-mini", crate::i18n::text("迷你播放器", "Mini player"), false, true),
            Stage => {
                pose.mix = d.stage.value();
                (
                    "dock-immersive",
                    if self.immersive.enabled {
                        crate::i18n::text("退出沉浸", "Exit immersive mode")
                    } else {
                        crate::i18n::text("沉浸模式", "Immersive mode")
                    },
                    self.immersive.enabled,
                    true,
                )
            }
            Center => (
                "dock-center",
                crate::i18n::text("控制中心", "Control Center"),
                self.immersive.sheet_open && self.immersive.sheet_tab != 3,
                true,
            ),
        };
        // Retry and Play share a porcelain disc. All other keys cast their
        // own silhouettes, with no separate cap around a selected glyph.
        let motion = ReliefMotion::default();
        let kind = if matches!(mark, Play | Retry) {
            ReliefKind::Disc
        } else {
            ReliefKind::Inscription
        };
        let radius = if matches!(mark, Play | Retry | Previous | Next) {
            20.
        } else {
            10.
        };
        let mut button = div()
            .id(id)
            .role(Role::Button)
            .aria_label(name)
            .w(px(width))
            .h(px(40.))
            .flex_none()
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .border_1()
            .border_color(gpui::rgba(0))
            .rounded(px(radius))
            .when(enabled, |b| {
                let focus = self.focus.get(id, cx).tab_stop(true);
                b.track_focus(&focus).relief_feedback_with_focus(
                    p,
                    active,
                    self.reduced,
                    kind,
                    motion.clone(),
                    &focus,
                )
            })
            .child(glyph(mark, p, pose, enabled.then_some(motion)))
            .when(
                matches!(mark, Like | Lyrics | Shuffle | Repeat | Mute | Stage),
                |b| {
                    b.aria_toggled(if active {
                        gpui::Toggled::True
                    } else {
                        gpui::Toggled::False
                    })
                },
            )
            .when(matches!(mark, Queue | Center), |b| b.aria_expanded(active))
            .when(mark == Center, |b| b.aria_keyshortcuts("G"))
            .when(mark == Stage, |b| b.aria_keyshortcuts("F"))
            .when(mark == Lyrics, |b| b.aria_keyshortcuts("L"))
            .when(pose.one, |b| b.aria_label(crate::i18n::text("单曲循环", "Repeat one")));
        if enabled {
            button = button
                .cursor_pointer()
                .focus_visible(move |s| s.border_color(rgb(p.focus_ring)))
                .on_click(cx.listener(move |s, _: &ClickEvent, w, cx| {
                    cx.stop_propagation();
                    s.dock_action(mark, w, cx);
                }));
        } else {
            button = button.opacity(0.38);
        }
        button
    }
    fn dock_timeline(
        &mut self,
        l: Layout,
        p: ControlPalette,
        fold: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let duration = self.transport_duration();
        let position = self
            .full_seek_preview
            .get()
            .unwrap_or(self.playhead.value());
        let d = &self.immersive.dock;
        let busy = d.loading.value();
        let lane = MediaScrubber::new(
            "dock-seek".into(),
            if self.pending_online.is_some() {
                0.
            } else {
                duration as f32
            },
            self.playhead.value(),
            &self.focus.get("dock.seek", cx).tab_stop(self.pending_online.is_none() && duration > 0.),
            self.full_seek_preview.clone(),
            |s: &mut Self, value, _, cx| s.commit_seek(value, cx),
        )
        .player_rail(d.emphasis.value(), d.pressure.value(), fold)
        .inspect(
            self.seek_ui.inspector.clone(),
            self.seek_ui.waveform.clone(),
        )
        .into_element(p, cx)
        .opacity(1. - 0.4 * busy);
        let mut rail = div()
            .id("dock-line-zone")
            .relative()
            .w(px(l.lane))
            .h(px(32.))
            .flex_none()
            .occlude()
            .hover_listener_mode(gpui::HoverListenerMode::InputModalityIndependent)
            .on_hover(cx.listener(|s, &over, _, cx| {
                s.immersive.dock.on_line = over;
                cx.notify()
            }));
        if duration > 0. && fold < 1. && self.listening.a.is_some() {
            let mut marks = div()
                .absolute()
                .left(px(8.))
                .right(px(8.))
                .top(px(10.))
                .h(px(12.))
                .opacity(1. - fold);
            for at in [self.listening.a, self.listening.b].into_iter().flatten() {
                marks = marks.child(
                    div()
                        .absolute()
                        .left(gpui::relative((at / duration).clamp(0., 1.) as f32))
                        .ml(px(-1.))
                        .w(px(2.))
                        .rounded(px(1.))
                        .h_full()
                        .bg(rgb(p.accent)),
                );
            }
            rail = rail.child(marks);
        }
        // Loop indices sit below the ceramic, so parking the thumb at A or B
        // never paints a second stripe across its face.
        rail = rail.child(lane);
        let time = |s: String| {
            div()
                .w(px(l.labels))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(11.5))
                .font_family("Consolas")
                .text_color(rgb(p.text))
                .opacity((1. - fold) * (1. - busy) * 0.87)
                .child(s)
        };
        div()
            .relative()
            .absolute()
            .bottom_0()
            .left_0()
            .flex()
            .flex_none()
            .items_center()
            .when(l.labels > 0., |row| row.child(time(clock(position as f64))))
            .child(rail)
            .when(l.labels > 0., |row| {
                row.child(time(if duration > 0. {
                    clock(duration)
                } else {
                    "—:—".into()
                }))
            })
    }

    pub(crate) fn render_floating_dock(&mut self, cx: &mut Context<Self>) -> AnyElement {
        use Mark::*;
        let mut p = self.palette();
        let fold = self.immersive.dock.shortening.value();
        let l = Layout::new(
            self.vw,
            self.pending_online.is_some() || self.has_online_item(),
            #[cfg(windows)]
            crate::desktop::mini_available(cx),
            #[cfg(not(windows))]
            false,
        );
        let backdrop = self
            .surface_backdrop(self.immersive.stage_visible())
            .is_some();
        // A full-bleed edge wash only, no rounded plate, blur pass or moving backdrop.
        let strength = if self.immersive.stage_visible() || backdrop {
            0.94
        } else {
            0.72
        };
        let height = LINE_CLEARANCE + 22.;
        let strength = strength * (1. - 0.82 * fold);
        let solid = 42. / height;
        if forma_ui::contrast_ratio(p.accent, p.canvas) < 3. {
            p.accent = crate::visual::oklch_contrast_accent(p.accent, p.canvas, !p.is_dark());
        }
        p.text_muted = p.text;
        let gradient = gpui::canvas(
            |_, _, _| (),
            move |b, _, w, _| {
                let edge = linear_gradient(
                    0.,
                    linear_color_stop(rgb(p.canvas).opacity(strength), solid),
                    linear_color_stop(rgb(p.canvas).opacity(0.), 1.),
                );
                w.paint_quad(gpui::fill(b, edge));
            },
        )
        .absolute()
        .bottom(px(-DOCK_BOTTOM))
        .left_0()
        .right_0()
        .h(px(height));
        let mut dock = div()
            .id("dock-focus")
            .role(Role::Toolbar)
            .aria_label(crate::i18n::text("播放栏", "Player controls"))
            .track_focus(self.immersive.dock_focus())
            .tab_group()
            .relative()
            .w_full()
            .h(px(ROW))
            .flex()
            .justify_center()
            .items_center()
            .child(gradient);
        let mut row = div()
            .id("dock-row")
            .relative()
            .w(px(l.width))
            .h(px(ROW))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .on_scroll(cx.listener(|s, event: &ScrollEvent, _, cx| {
                cx.stop_propagation();
                if s.full_seek_preview.get().is_some() || s.volume_drag.get() {
                    return;
                }
                let steps = match event.delta {
                    ScrollDelta::Lines(delta) => delta.y,
                    ScrollDelta::Pixels(delta) => f32::from(delta.y) / 36.,
                };
                if steps.abs() > 0.001 {
                    s.adjust_volume(steps * 0.02, cx);
                }
            }));
        let dock_y = fold * 8.;
        if fold < 0.995 {
            let opacity = 1. - fold;
            let bank = || {
                div()
                    .absolute()
                    .top(px(dock_y))
                    .h(px(KEYS))
                    .flex()
                    .items_center()
                    .opacity(opacity)
            };
            let retry = self.online_play_error.is_some()
                && self.pending_online.is_none()
                && !self.snap.playing
                && self.online_queue.get(self.online_queue_pos).is_some();
            let mut left = bank().left_0().child(
                div()
                    .w(px(l.track))
                    .pr(px(4.))
                    .flex_none()
                    .overflow_hidden()
                    .child(self.dock_track(p, false, cx)),
            );
            if !l.compact {
                left = left.child(self.dock_button(Like, p, l.target, cx));
            }
            if l.download {
                left = left.child(self.dock_button(Download, p, l.target, cx));
            }
            let slots = if l.wide { 5. } else { 3. };
            let mut center = bank().left(px((l.width - slots * l.target) * 0.5));
            if l.wide {
                center = center.child(self.dock_button(Shuffle, p, l.target, cx));
            }
            for mark in [Previous, if retry { Retry } else { Play }, Next] {
                center = center.child(self.dock_button(mark, p, l.target, cx));
            }
            if l.wide {
                center = center.child(self.dock_button(Repeat, p, l.target, cx));
            }
            let meter = TactileSlider::new(
                "dock-volume".into(),
                self.snap.volume,
                0.,
                1.,
                &self.focus.get("dock.volume", cx).tab_stop(true),
                self.volume_drag.clone(),
                |s: &mut Self, v, _, cx| s.adjust_volume(v - s.snap.volume, cx),
            )
            .label(crate::i18n::text("音量", "Volume"))
            .volume_fader()
            .fill(true)
            .step(0.01)
            .reduced_motion(self.reduced)
            .into_element(p, self.metrics(), cx);
            let mut right = bank()
                .right_0()
                .justify_end()
                .child(self.dock_button(Mute, p, l.target, cx))
                .child(
                    div()
                        .id("dock-meter")
                        .w(px(l.meter))
                        .flex_none()
                        .on_hover(cx.listener(|s, &hover, _, cx| {
                            s.immersive.dock.on_volume = hover;
                            cx.notify();
                        }))
                        .child(meter),
                );
            if !l.compact {
                right = right
                    .child(self.dock_button(Lyrics, p, l.target, cx))
                    .child(self.dock_button(Queue, p, l.target, cx))
                    .child(self.dock_button(Stage, p, l.target, cx));
            }
            #[cfg(windows)]
            if l.mini {
                right = right.child(self.dock_button(Mini, p, l.target, cx));
            }
            right = right.child(self.dock_button(Center, p, l.target, cx));
            row = row.child(left).child(center).child(right);
        }
        // Keep the same scrubber mounted throughout the transition, including
        // pointer capture and the fine-seek inspector.
        row = row.child(self.dock_timeline(l, p, fold, cx));
        if self.volume_drag.get() || self.immersive.dock.on_volume {
            let right = (self.vw - l.width) * 0.5 + l.target * l.after_meter;
            dock = dock.child(
                div()
                    .absolute()
                    .right(px(right))
                    .bottom(px(ROW - KEYS - 3.))
                    .line_height(px(12.))
                    .opacity(1. - fold)
                    .w(px(l.meter))
                    .flex()
                    .justify_center()
                    .text_size(px(11.))
                    .text_color(rgb(p.text))
                    .child(format!("{:.0}%", self.snap.volume * 100.)),
            );
        }
        dock.child(row).into_any_element()
    }
}

#[cfg(test)]
mod tests;

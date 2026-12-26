use super::*;
use crate::state::listening_tools::StopAt;

#[derive(Clone, Copy)]
enum Control {
    Minutes(i32),
    Start,
    Track,
    Album,
    Cancel,
    Mark(bool),
    Count,
    Clear,
}

fn timer_minutes(current: u32, change: i32) -> u32 {
    let step = match (current, change) {
        (1..=5, -5) => -1,
        (1..=4, 5) => 1,
        _ => change,
    };
    current.saturating_add_signed(step).clamp(1, 180)
}

fn minute_icon(change: i32) -> IconSource {
    if change > 0 {
        icon(IconKind::Plus)
    } else {
        // Same 24 dp grid, centre line, cap and span as IconKind::Plus.
        // Neither button depends on the text font's mathematical baseline.
        const MINUS: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">
            <path d="M5.2 12h13.6" fill="none" stroke="black" stroke-width="2.05" stroke-linecap="round"/>
        </svg>"#;
        IconSource::svg(MINUS)
    }
}

#[test]
fn timer_keys_announce_the_same_step_as_the_action() {
    for (start, less, more) in [(1, 1, 2), (4, 3, 5), (5, 4, 10), (30, 25, 35), (180, 175, 180)] {
        assert_eq!(timer_minutes(start, -5), less);
        assert_eq!(timer_minutes(start, 5), more);
    }
}

#[gpui::test]
fn center_keyboard_wraps_over_the_scrim_and_keeps_the_timer_in_view(cx: &mut gpui::TestAppContext) {
    use gpui::{Entity, InputEvent, KeyUpEvent, Keystroke, Render, size};

    // Exercise GPUI's real tab order and focus containment without a system
    // audio device, platform title bar or renderer-specific scene backdrop.
    struct Host(Entity<AppState>);
    impl Render for Host {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            self.0.update(cx, |s, cx| {
                let timer = s.center_row("listening", cx).child(s.listening_panel(cx));
                div().id("root").size_full().track_focus(&s.immersive.stage_focus)
                    .on_key_down(cx.listener(AppState::handle_stage_key))
                    .child(div().id("behind-scrim").tab_index(0).size(px(24.)))
                    .child(div().id("sheet").tab_group().track_focus(&s.immersive.sheet_focus)
                        .h(px(220.)).w_full().overflow_y_scroll()
                        .track_scroll(&s.immersive.section_scrolls[2])
                        .child(div().h(px(250.))).child(timer))
                    .child(div().id("dock").tab_group().track_focus(s.immersive.dock_focus())
                        .child(div().id("dock-center").size(px(36.))
                            .track_focus(&s.focus.get("dock-center", cx).tab_stop(true))))
            })
        }
    }
    let root = tempfile::tempdir().unwrap();
    let state = cx.new(|cx| AppState::new(cx, root.path().to_owned()));
    state.update(cx, |s, _| {
        s.reduced = true;
        s.immersive.sheet_open = true;
        s.immersive.sheet_tab = 2;
    });
    let win = cx.open_window(size(px(450.), px(320.)), |_, _| Host(state.clone()));
    cx.run_until_parked();
    win.update(cx, |_, w, cx| state.read(cx).immersive.sheet_focus.clone().focus(w, cx)).unwrap();
    let press = |cx: &mut gpui::TestAppContext, key: &'static str, target: &str| {
        cx.simulate_keystrokes(win.into(), key);
        win.update(cx, |_, w, cx| {
            w.dispatch_event(KeyUpEvent { keystroke: Keystroke::parse(key).unwrap() }.to_platform_input(), cx);
            w.refresh();
        }).unwrap();
        cx.run_until_parked();
        win.update(cx, |_, w, cx| state.update(cx, |s, cx| {
            assert!(s.focus.get(target, cx).is_focused(w), "{key} should focus {target}");
        })).unwrap();
    };
    press(cx, "tab", "timer:down");
    state.update(cx, |s, _| assert!(s.immersive.section_scrolls[2].offset().y < px(0.)));
    press(cx, "shift-tab", "dock-center");
    press(cx, "tab", "timer:down");
    press(cx, "tab", "timer:start");
    press(cx, "enter", "timer:cancel");
    press(cx, "space", "timer:start");
    press(cx, "tab", "timer:up");
    // Track/album and both endpoints are unavailable without a local track.
    press(cx, "tab", "ab:count");
    for passes in [5, 0, 2, 3] {
        press(cx, "space", "ab:count");
        state.update(cx, |s, _| {
            assert_eq!(s.listening.passes, passes);
            assert!(s.listening.stop.is_none() && !s.snap.playing);
        });
    }
    press(cx, "shift-tab", "timer:up");
}

impl AppState {
    pub(crate) fn open_listening_tools(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.cancel_eq_drag();
        self.immersive.sheet_tab = 2;
        if !self.immersive.sheet_open {
            self.toggle_control_center(win, cx);
        }
        self.immersive.section_scrolls[2].set_offset(Default::default());
        if win.last_input_was_keyboard() {
            let action = if self.listening.stop.is_some() { "timer:cancel" } else { "timer:start" };
            self.focus.get(action, cx).focus(win, cx);
        }
        cx.notify();
    }

    fn listen_action(&mut self, action: Control, cx: &mut Context<Self>) {
        match action {
            Control::Minutes(n) => {
                self.listening.minutes = timer_minutes(self.listening.minutes, n);
            }
            Control::Start => {
                let deadline =
                    Instant::now() + Duration::from_secs(60 * u64::from(self.listening.minutes));
                self.set_stop_at(Some(StopAt::Deadline(deadline)), cx);
            }
            Control::Track => self.set_stop_at(Some(StopAt::Track), cx),
            Control::Album => self.set_stop_at(Some(StopAt::Album), cx),
            Control::Cancel => self.set_stop_at(None, cx),
            Control::Mark(b) => self.mark_section(b, cx),
            Control::Count => {
                self.listening.passes = match self.listening.passes {
                    2 => 3,
                    3 => 5,
                    5 => 0,
                    _ => 2,
                };
            }
            Control::Clear => self.exit_section(cx),
        }
        cx.notify();
    }

    pub(super) fn listening_panel(&self, cx: &mut Context<Self>) -> Div {
        let palette = self.center_palette();
        let metrics = self.metrics();
        let tools = &self.listening;
        let mut button =
            |id: &'static str, title: &str, action: Control, enabled: bool, accent: bool| {
                let command = Button::new(id.into(), title.to_owned())
                    .variant(if accent {
                        ButtonVariant::Tinted
                    } else {
                        ButtonVariant::Secondary
                    });
                // The two numeric commands retain their pitch as the value
                // changes. Each endpoint stays down until the markers clear.
                let command = match action {
                    Control::Start => command
                        .variant(ButtonVariant::Elevated)
                        .ceramic_size(if crate::i18n::wide() { 124. } else { 94. }, 32.),
                    Control::Count => command
                        .leading_icon(icon(IconKind::Repeat), 14.)
                        .ceramic_size(if crate::i18n::wide() { 112. } else { 72. }, 32.),
                    Control::Minutes(change) => command
                        .with_icon(minute_icon(change), 16.)
                        .ceramic_size(32., 32.),
                    Control::Mark(false) => command.selected(tools.a.is_some()),
                    Control::Mark(true) => command.selected(tools.b.is_some()),
                    _ => command,
                };
                let button = command
                    .disabled(!enabled)
                    .focus(&self.focus.get(id, cx))
                    .on_click(cx.listener(move |this, event: &ClickEvent, w, cx| {
                        this.listen_action(action, cx);
                        if !matches!(event, ClickEvent::Keyboard(_)) { return; }
                        // Keep the next action available when the current key
                        // disappears or becomes disabled.
                        let next = match action {
                            Control::Start | Control::Track | Control::Album => "timer:cancel",
                            Control::Cancel => "timer:start",
                            Control::Minutes(_) if matches!(this.listening.minutes, 1 | 180) => "timer:start",
                            Control::Mark(false) if this.listening.a.is_some() => "ab:b",
                            Control::Mark(true) if this.listening.b.is_some() => "ab:end",
                            Control::Clear if this.selected.is_some() && this.transport_duration() > 0. => "ab:a",
                            Control::Clear => "ab:count",
                            _ => return,
                        };
                        this.focus.get(next, cx).focus(w, cx);
                    }))
                    .into_animated_element(palette, metrics, self.reduced)
                    .flex_none()
                    .min_w(px(32.))
                    .h(px(32.))
                    .text_size(px(12.))
                    .px(px(6.))
                    .py_0();
                if let Control::Minutes(change) = action {
                    let step = timer_minutes(tools.minutes, change).abs_diff(tools.minutes);
                    let unit = crate::ui_format!("{:.0} 分钟", "{:.0} min", step as f32);
                    let timer = crate::i18n::text("睡眠定时", "Sleep timer");
                    button.aria_label(format!("{timer} {title} {unit}"))
                } else {
                    button
                }
            };
        let row = || {
            div()
                .w_full()
                .flex_none()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(4.))
        };
        let heading = |title: &'static str, status: String| {
            row()
                .child(
                    div()
                        .flex_none()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(13.))
                        .child(title),
                )
                .child(
                    div()
                        .min_w_0()
                        .text_right()
                        .line_clamp(2)
                        .text_size(px(11.5))
                        .line_height(px(15.))
                        .text_color(rgb(palette.glass_text_muted()))
                        .child(status),
                )
        };
        let ready = self.transport_duration() > 0.;
        let status = match tools.stop {
            Some(StopAt::Track) => crate::i18n::text("这首播完停止", "Stop after this track").to_owned(),
            Some(StopAt::Album) => crate::i18n::text("这张专辑播完停止", "Stop after this album").to_owned(),
            Some(StopAt::Deadline(_)) => crate::ui_format!(
                "剩余 {}", "{} left",
                clock(tools.remaining(Instant::now()).unwrap_or(0) as f64)
            ),
            None => crate::i18n::text("未开启", "Off").to_owned(),
        };
        let timer = if tools.stop.is_some() {
            row()
                .child(heading(crate::i18n::text("睡眠定时", "Sleep timer"), status).flex_1().min_w_0())
                .child(button("timer:cancel", crate::i18n::text("取消", "Cancel"), Control::Cancel, true, true))
        } else {
            let start = crate::ui_format!("{} 分钟后停", "Stop in {} min", tools.minutes);
            // The +/- targets stay put as the duration crosses 9 and 99.
            // Keep each set of choices together if a translation wraps.
            let duration = div().flex().flex_none().items_center().gap(px(5.))
                .child(button("timer:down", "−", Control::Minutes(-5), tools.minutes > 1, false))
                .child(button("timer:start", &start, Control::Start, true, true))
                .child(button("timer:up", "+", Control::Minutes(5), tools.minutes < 180, false));
            let boundary = div().flex().flex_none().items_center().gap(px(2.))
                .child(button("timer:track", crate::i18n::text("本曲结束", "End of track"),
                    Control::Track, ready, false))
                .child(button("timer:album", crate::i18n::text("专辑结束", "End of album"),
                    Control::Album, ready, false));
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(3.))
                .child(heading(crate::i18n::text("睡眠定时", "Sleep timer"), status))
                .child(row().flex_wrap().child(duration).child(boundary))
        };
        let local = ready && self.selected.is_some();
        let running = tools.b.is_some();
        let label = match (tools.a, tools.b) {
            (Some(a), Some(b)) => crate::ui_format!(
                "{} – {}  ·  第 {} 遍", "{} – {}  ·  Pass {}",
                clock(a),
                clock(b),
                self.snap.section_pass.unwrap_or(1)
            ),
            (Some(a), None) => crate::ui_format!("A {}  ·  设 B 后开始", "A {}  ·  Set B to start", clock(a)),
            _ if !local => crate::i18n::text("适用于本地曲目", "Local tracks only").to_owned(),
            _ => crate::i18n::text("播放到起点时设 A", "Set A at the start point").to_owned(),
        };
        let count = if tools.passes == 0 {
            crate::i18n::text("无限", "Forever").into()
        } else {
            crate::ui_format!("{} 遍", "{} passes", tools.passes)
        };
        let marker_width = px(if crate::i18n::wide() { 64. } else { 48. });
        let markers = div().flex().flex_none().items_center().gap(px(4.))
            .child(button(
                "ab:a",
                crate::i18n::text("设 A", "Set A"),
                Control::Mark(false),
                local && !running,
                local && tools.a.is_none(),
            ).min_w(marker_width))
            .child(button(
                "ab:b",
                crate::i18n::text("设 B", "Set B"),
                Control::Mark(true),
                local && tools.a.is_some() && !running,
                tools.a.is_some() && !running,
            ).min_w(marker_width));
        let options = div().flex().flex_none().items_center().gap(px(8.))
            .child(button("ab:count", &count, Control::Count, !running, false)
                .aria_label(format!("{} · {count}", crate::i18n::text("A–B 循环", "A–B loop"))))
            .child(button(
                "ab:end",
                if running { crate::i18n::text("退出循环", "End loop") } else { crate::i18n::text("清除", "Clear") },
                Control::Clear,
                tools.a.is_some(),
                running,
            ));
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w_full()
            .gap(px(4.))
            .px(px(10.))
            .pt(px(11.)).pb(px(7.))
            .child(timer)
            .child(heading(crate::i18n::text("A–B 循环", "A–B loop"), label).mt(px(6.)))
            .child(row().flex_wrap().child(markers).child(options))
    }
}

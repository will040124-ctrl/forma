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

impl AppState {
    pub(crate) fn open_listening_tools(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.immersive.tab_dir = if self.immersive.sheet_tab > 2 {
            -1.
        } else {
            1.
        };
        self.immersive.sheet_tab = 2;
        if !self.immersive.sheet_open {
            self.toggle_control_center(win, cx);
        }
        cx.notify();
    }

    fn listen_action(&mut self, action: Control, cx: &mut Context<Self>) {
        match action {
            Control::Minutes(n) => {
                let n = match (self.listening.minutes, n) {
                    (1..=5, -5) => -1,
                    (1..=4, 5) => 1,
                    _ => n,
                };
                self.listening.minutes = self
                    .listening
                    .minutes
                    .saturating_add_signed(n)
                    .clamp(1, 180);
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
        let palette = self.palette();
        let metrics = self.metrics();
        let tools = &self.listening;
        let button =
            |id: &'static str, title: &str, action: Control, enabled: bool, accent: bool| {
                Button::new(id.into(), title.to_owned())
                    .variant(if accent {
                        ButtonVariant::Tinted
                    } else {
                        ButtonVariant::Ghost
                    })
                    .disabled(!enabled)
                    .pill()
                    .on_click(cx.listener(move |this, _, _, cx| this.listen_action(action, cx)))
                    .into_element(palette, metrics)
                    .flex_none()
                    .text_size(px(12.))
                    .px(px(7.))
                    .py(px(4.))
            };
        let row = || {
            div()
                .w_full()
                .flex_none()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(2.))
        };
        let heading = |title: &'static str, status: String| {
            row()
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(13.))
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(rgb(palette.glass_text_muted()))
                        .child(status),
                )
        };
        let ready = self.transport_duration() > 0.;
        let status = match tools.stop {
            Some(StopAt::Track) => "这首播完停止".to_owned(),
            Some(StopAt::Album) => "这张专辑播完停止".to_owned(),
            Some(StopAt::Deadline(_)) => format!(
                "剩余 {}",
                clock(tools.remaining(Instant::now()).unwrap_or(0) as f64)
            ),
            None => "未开启".to_owned(),
        };
        let timer = if tools.stop.is_some() {
            row()
                .child(heading("睡眠定时", status).flex_1().min_w_0())
                .child(button("timer:cancel", "取消", Control::Cancel, true, true))
        } else {
            let start = format!("{} 分钟后停", tools.minutes);
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(3.))
                .child(heading("睡眠定时", status))
                .child(
                    row()
                        .child(button(
                            "timer:down",
                            "−",
                            Control::Minutes(-5),
                            tools.minutes > 1,
                            false,
                        ))
                        .child(button("timer:start", &start, Control::Start, true, true))
                        .child(button(
                            "timer:up",
                            "+",
                            Control::Minutes(5),
                            tools.minutes < 180,
                            false,
                        ))
                        .child(button(
                            "timer:track",
                            "本曲结束",
                            Control::Track,
                            ready,
                            false,
                        ))
                        .child(button(
                            "timer:album",
                            "专辑结束",
                            Control::Album,
                            ready,
                            false,
                        )),
                )
        };
        let local = ready && self.selected.is_some();
        let running = tools.b.is_some();
        let label = match (tools.a, tools.b) {
            (Some(a), Some(b)) => format!(
                "{} – {}  ·  第 {} 遍",
                clock(a),
                clock(b),
                self.snap.section_pass.unwrap_or(1)
            ),
            (Some(a), None) => format!("A {}  ·  设 B 后开始", clock(a)),
            _ if !local => "适用于本地曲目".to_owned(),
            _ => "播放到起点时设 A".to_owned(),
        };
        let count = if tools.passes == 0 {
            "无限".into()
        } else {
            format!("{} 遍", tools.passes)
        };
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w_full()
            .gap(px(8.))
            .p(px(10.))
            .rounded(px(forma_ui::RadiusScale::TILE))
            .border_1()
            .border_color(gpui::rgba(palette.elevation().hairline))
            .bg(gpui::rgba(palette.elevation().well_bg))
            .child(timer)
            .child(
                div()
                    .h(px(1.))
                    .w_full()
                    .bg(gpui::rgba(palette.elevation().hairline)),
            )
            .child(heading("A–B 循环", label))
            .child(
                row()
                    .child(button(
                        "ab:a",
                        "设 A",
                        Control::Mark(false),
                        local && !running,
                        local && tools.a.is_none(),
                    ))
                    .child(button(
                        "ab:b",
                        "设 B",
                        Control::Mark(true),
                        local && tools.a.is_some() && !running,
                        tools.a.is_some() && !running,
                    ))
                    .child(button("ab:count", &count, Control::Count, !running, false))
                    .child(button(
                        "ab:end",
                        if running { "退出循环" } else { "清除" },
                        Control::Clear,
                        tools.a.is_some(),
                        running,
                    )),
            )
    }
}

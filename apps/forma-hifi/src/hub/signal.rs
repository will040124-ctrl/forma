//! Render only observed properties of the opened stream. A selected output
//! preference, a shared mixer and a DAC are three different things.
use super::*;
use forma_audio::{OutputMode, Snapshot};

#[derive(PartialEq, Eq, Debug)]
enum Route {
    Waiting,
    Failed,
    Reconnecting,
    Dop,
    Exact,
    SharedFallback,
    Shared,
    Processed,
    Exclusive,
}

impl Route {
    fn read(s: &Snapshot) -> Self {
        if s.output_reconnecting {
            Self::Reconnecting
        } else if s.output_error.is_some() {
            Self::Failed
        } else if !s.output_open {
            Self::Waiting
        } else if s.dsd_dop {
            Self::Dop
        } else if s.bit_perfect {
            Self::Exact
        } else if s.mode == OutputMode::Shared {
            if s.route.exclusive_error.is_some() {
                Self::SharedFallback
            } else {
                Self::Shared
            }
        } else if s.dsp_active || s.resampled || gain_changed(s) {
            Self::Processed
        } else {
            Self::Exclusive
        }
    }
    fn label(&self) -> &'static str {
        match self {
            Self::Waiting => "待机",
            Self::Failed => "输出中断",
            Self::Reconnecting => "正在重连",
            Self::Dop => "DoP 直通",
            Self::Exact => "Bit-perfect",
            Self::SharedFallback => "回退至共享",
            Self::Shared => "共享混音",
            Self::Processed => "独占 · 已处理",
            Self::Exclusive => "独占输出",
        }
    }
    fn color(&self, p: ControlPalette) -> u32 {
        match self {
            Self::Waiting => p.text_muted,
            Self::Failed => p.error,
            Self::SharedFallback | Self::Reconnecting => {
                if !p.is_dark() {
                    0x975a22
                } else {
                    0xffca90
                }
            }
            _ => p.accent,
        }
    }
}
fn gain_changed(s: &Snapshot) -> bool {
    (s.volume - 1.).abs() >= 1e-6
}

fn device_issue(text: &str) -> String {
    let lower = text.to_ascii_lowercase();
    if lower.contains("disconnected") || lower.contains("selected device unavailable") {
        "所选设备已断开或被禁用。请重新连接，或选择其他设备。".to_owned()
    } else if lower.contains("device_in_use") || lower.contains("0x8889000a") {
        "设备正在被其他应用占用。".to_owned()
    } else if lower.contains("unsupported_format") || lower.contains("no compatible pcm format") {
        "设备未接受请求的音频格式。".to_owned()
    } else if lower.contains("exclusive_mode_not_allowed") {
        "该设备未允许独占访问。".to_owned()
    } else {
        text.to_owned()
    }
}

fn reasons(s: &Snapshot) -> Vec<(&'static str, String)> {
    let mut out = Vec::new();
    let route = Route::read(s);
    if route == Route::Reconnecting {
        out.push(("设备", "正在重新连接，连接完成后更新信号链路。".into()));
    }
    if let Some(e) = s.output_error.as_deref() {
        out.push(("输出", device_issue(e)));
    }
    if let Some(e) = s.route.exclusive_error.as_deref() {
        if route == Route::SharedFallback {
            out.push((
                "回退",
                format!("独占协商失败，已改用共享输出。{}", device_issue(e)),
            ));
        } else if !s.output_open {
            out.push(("独占", device_issue(e)));
        }
    }
    if !s.output_open || matches!(route, Route::Failed | Route::Reconnecting) {
        if out.is_empty() {
            out.push((
                "待机",
                "播放后显示实际采样率、音量处理和设备协商结果。".into(),
            ));
        }
        return out;
    }
    if route == Route::Dop {
        out.push((
            "直通",
            "DoP 使用 PCM 帧封装 DSD，载波频率不代表转换为 PCM。已旁路软件音量和 DSP。".into(),
        ));
        return out;
    }
    if route == Route::Exact {
        out.push((
            "直通",
            "独占输出保留了已确认的 PCM 精度和原采样率，软件音量为 100%，DSP 未介入。".into(),
        ));
        return out;
    }
    let dsd = s.spec.codec.to_ascii_uppercase().starts_with("DSD");
    if dsd {
        out.push((
            "解码",
            "当前使用 DSD 转 PCM 路径，后续处理基于转换后的信号。".into(),
        ));
    }
    let rate = s.spec.sample_rate;
    let sink = s.output_rate;
    if s.resampled {
        out.push((
            "采样率",
            format!(
                "Forma 将 {} kHz 重采样至 {} kHz，以匹配输出格式。",
                rate_khz(rate),
                rate_khz(sink)
            ),
        ));
    }
    if s.mode == OutputMode::Shared {
        match s.route.mix_format {
            Some((mix, _)) if mix != sink => out.push((
                "采样率",
                format!(
                    "Forma 提交 {} kHz，Windows 为共享混音转换至 {} kHz。",
                    rate_khz(sink),
                    rate_khz(mix)
                ),
            )),
            Some((mix, _)) => out.push((
                "混音",
                format!(
                    "Windows 在 {} kHz 混音。共享模式无法确认逐位直通。",
                    rate_khz(mix)
                ),
            )),
            None => out.push((
                "混音",
                "Windows 负责共享混音。当前没有系统混音格式，无法判断系统是否重采样。".into(),
            )),
        }
    } else if !s.exact_pcm && !dsd {
        out.push((
            "精度",
            "解码器无法确认源流的整数 PCM 精度，即使独占也无法确认逐位直通。".into(),
        ));
    }
    if s.output_bits > 0 && s.spec.bit_depth > s.output_bits {
        out.push((
            "位深",
            format!(
                "解码流为 {} bit，协商的输出格式为 {} bit。",
                s.spec.bit_depth, s.output_bits
            ),
        ));
    }
    if let Some(db) = s.comparison_gain_db {
        out.push(("版本试听", format!("响度匹配使用 {db:+.1} dB 数字增益，暂时代替常规响度均衡。")));
    }
    if s.dsp_active {
        out.push(("DSP", format!("{} 正在调整音频采样值。", s.dsp_summary)));
    }
    if gain_changed(s) {
        out.push((
            "音量",
            if s.volume == 0. {
                "软件静音，输出采样值归零。".into()
            } else {
                format!(
                    "软件音量为 {:.1}%，对 PCM 应用了数字增益。",
                    100. * s.volume
                )
            },
        ));
    }
    out
}

impl AppState {
    pub(crate) fn render_signal_path(&self, header_action: Option<AnyElement>) -> AnyElement {
        let p = self.palette();
        let s = &self.snap;
        let route = Route::read(s);
        let color = route.color(p);
        let has_track = !s.track.as_os_str().is_empty();
        let live = s.output_open && !s.output_reconnecting && s.output_error.is_none();
        let codec = s.spec.codec.to_ascii_uppercase();
        let src = if !has_track {
            "未选择曲目".to_owned()
        } else if codec.starts_with("DSD") {
            // The decoder reports the PCM or DoP carrier format in spec.
            format!("{codec} · 1 bit · {} ch", s.spec.channels)
        } else {
            format!(
                "{codec} · {} · {} ch",
                source_resolution(&s.spec),
                s.spec.channels
            )
        };
        let decode = if !has_track {
            "等待音频流".to_owned()
        } else if s.dsd_dop {
            "原生 DSD · DoP v1.1".into()
        } else if codec.starts_with("DSD") {
            format!("DSD → PCM · {}", source_resolution(&s.spec))
        } else if s.exact_pcm {
            "PCM · 已确认源流精度".into()
        } else {
            "32-bit Float".into()
        };
        let dsp = if !live {
            "等待连接".into()
        } else if s.dsd_dop {
            "旁路 DSP 与软件音量".into()
        } else {
            let mode = if s.dsp_active {
                s.dsp_summary.as_str()
            } else {
                "DSP 旁路"
            };
            let suffix = if s.resampled {
                " · 应用重采样"
            } else {
                ""
            };
            if let Some(db) = s.comparison_gain_db {
                format!("版本试听 · 数字增益 {db:+.1} dB · {mode} · 音量 {:.0}%{suffix}", 100. * s.volume)
            } else {
                format!("{mode} · 音量 {:.0}%{suffix}", 100. * s.volume)
            }
        };
        let sink = if !live {
            "等待打开设备".into()
        } else {
            let kind = if s.mode == OutputMode::Exclusive {
                "独占"
            } else {
                "共享"
            };
            format!(
                "WASAPI {kind} · {} kHz / {} bit",
                rate_khz(s.output_rate),
                s.output_bits
            )
        };
        let mut chain = div().relative().flex().flex_col().gap(px(7.)).child(
            div()
                .absolute()
                .left(px(3.))
                .top(px(9.))
                .bottom(px(9.))
                .w(px(1.))
                .bg(rgba(p.elevation().hairline)),
        );
        for (name, text, ready) in [
            ("音源", src, has_track),
            ("解码", decode, has_track),
            ("处理", dsp, live),
            ("输出", sink, live),
        ] {
            chain = chain.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(9.))
                    .child(
                        div()
                            .size(px(7.))
                            .flex_none()
                            .rounded_full()
                            .bg(rgb(if ready { color } else { p.text_muted })),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(12.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(p.text))
                            .child(name),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(11.5))
                            .text_color(rgb(p.glass_text_muted()))
                            .child(text),
                    ),
            );
        }
        div()
            .w_full()
            .flex_none()
            .rounded(px(RadiusScale::TILE))
            .p(px(14.))
            .bg(rgba(p.glass().plate_sub_tint))
            .border_1()
            .border_color(rgba(p.elevation().cap_border))
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(p.text))
                            .child("信号链路"),
                    )
                    .child(
                        div()
                            .px(px(8.))
                            .py(px(3.))
                            .rounded_full()
                            .bg(color_alpha(color, 24))
                            .text_color(rgb(color))
                            .text_size(px(11.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(route.label()),
                    )
                    .children(header_action),
            )
            .child(chain)
            .into_any_element()
    }

    pub(super) fn output_explanation(&self) -> AnyElement {
        let p = self.palette();
        let mut block = div()
            .w_full()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(9.))
            .px(px(14.))
            .py(px(12.))
            .rounded(px(RadiusScale::TILE))
            .bg(color_alpha(p.accent, 14))
            .child(
                div()
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(p.text))
                    .child("音频经过了哪些处理？"),
            );
        for (name, text) in reasons(&self.snap) {
            block = block.child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(8.))
                    .text_size(px(12.))
                    .line_height(px(18.))
                    .child(
                        div()
                            .w(px(42.))
                            .flex_none()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(p.accent))
                            .child(name),
                    )
                    .child(div().flex_1().min_w_0().text_color(rgb(p.text)).child(text)),
            );
        }
        block.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Snapshot {
        let mut s =
            forma_audio::Engine::spawn(|| Box::new(forma_audio::NullSink::new())).snapshot();
        s.spec = forma_audio::AudioSpec {
            sample_rate: 44100,
            channels: 2,
            bit_depth: 24,
            codec: "FLAC".into(),
        };
        s.output_open = true;
        s.mode = OutputMode::Shared;
        s.output_rate = 44100;
        s.output_bits = 32;
        s.volume = 1.;
        s.route.mix_format = Some((48000, 32));
        s
    }
    #[test]
    fn distinguish_which_side_converts_shared_audio() {
        let mut s = fixture();
        let r = reasons(&s);
        assert!(r.iter().any(|(_, line)| line.contains("Windows")
            && line.contains("44.1 kHz")
            && line.contains("48 kHz")));
        s.resampled = true;
        s.output_rate = 48000;
        let r = reasons(&s);
        assert!(r.iter().any(|(_, line)| line.contains("Forma 将 44.1 kHz")));
        assert!(
            !r.iter()
                .any(|(_, line)| line.contains("Windows 为共享混音转换"))
        );
        s.resampled = false;
        s.output_rate = 44100;
        s.route.mix_format = None;
        assert!(reasons(&s)[0].1.contains("无法判断"));
    }
    #[test]
    fn report_real_fallback_without_conflating_it_with_loss_of_device() {
        let mut s = fixture();
        s.route.exclusive_error = Some("No compatible PCM format".into());
        s.dsp_active = true;
        s.dsp_summary = "PEQ(暖声)".into();
        s.volume = 0.5;
        assert_eq!(Route::read(&s), Route::SharedFallback);
        let r = reasons(&s);
        for detail in ["未接受", "PEQ", "50.0%"] {
            assert!(r.iter().any(|(_, v)| v.contains(detail)));
        }
        s.output_open = false;
        s.output_error = Some("Selected device is disconnected or disabled".into());
        assert_eq!(Route::read(&s), Route::Failed);
        assert!(!reasons(&s).iter().any(|(_, v)| v.contains("已改用共享")));
        s.output_reconnecting = true;
        assert_eq!(Route::read(&s), Route::Reconnecting);
    }
    #[test]
    fn dop_carrier_is_not_a_pcm_conversion() {
        let mut s = fixture();
        s.mode = OutputMode::Exclusive;
        s.dsd_dop = true;
        s.volume = 0.8;
        assert_eq!(Route::read(&s), Route::Dop);
        assert_eq!(reasons(&s).len(), 1);
        assert!(reasons(&s)[0].1.contains("旁路"));
    }
}

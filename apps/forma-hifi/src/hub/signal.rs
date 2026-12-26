//! Render only observed properties of the opened stream. A selected output
//! preference, a shared mixer and a DAC are three different things.
use super::*;
use crate::i18n::text as tr;
use forma_audio::{OutputMode, Snapshot};
mod diagnostics;

#[derive(PartialEq, Eq, Debug)]
enum Route {
    SourceError,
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
        if s.playback_error.is_some() && !s.playing {
            Self::SourceError
        } else if s.output_reconnecting {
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
        } else if s.dsp_active || s.dsp_pending || s.resampled || gain_changed(s) {
            Self::Processed
        } else {
            Self::Exclusive
        }
    }
    fn label(&self) -> &'static str {
        match self {
            Self::Waiting => tr("待机", "Idle"),
            Self::SourceError => tr("音源异常", "Source error"),
            Self::Failed => tr("输出中断", "Output lost"),
            Self::Reconnecting => tr("正在重连", "Reconnecting"),
            Self::Dop => tr("DoP 直通", "DoP passthrough"),
            Self::Exact => tr("符合直通条件", "Bit-perfect eligible"),
            Self::SharedFallback => tr("回退至共享", "Shared fallback"),
            Self::Shared => tr("共享混音", "Shared mix"),
            Self::Processed => tr("独占 · 已处理", "Exclusive · Processed"),
            Self::Exclusive => tr("独占输出", "Exclusive"),
        }
    }
    fn color(&self, p: ControlPalette) -> u32 {
        match self {
            Self::Waiting => p.text_muted,
            Self::Failed | Self::SourceError => p.error,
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

/// A paused WASAPI stream may still refer to the old default. Only describe it
/// as the current output while it is running. Predict the next target by ID.
fn endpoint<'a>(
    s: &'a Snapshot,
    list: Option<&'a forma_audio::OutputDeviceList>,
    pinned: Option<&str>,
    list_failed: bool,
) -> (&'static str, &'a str) {
    if s.playing && s.output_open && !s.output_reconnecting && s.output_error.is_none() {
        return (
            tr("当前输出", "Current output"),
            s.route
                .endpoint
                .as_deref()
                .unwrap_or(tr("设备未返回名称", "Device name unavailable")),
        );
    }
    let Some(list) = list else {
        return (
            tr("目标设备", "Target device"),
            if list_failed {
                tr("无法读取设备列表", "Can’t list devices")
            } else {
                tr("正在读取…", "Loading…")
            },
        );
    };
    if let Some(target) = list.target(pinned) {
        return (tr("目标设备", "Target device"), &target.name);
    }
    if pinned.is_some() {
        (
            tr("目标设备", "Target device"),
            tr("指定设备未连接", "Selected device disconnected"),
        )
    } else if list.devices.is_empty() {
        (
            tr("目标设备", "Target device"),
            tr("未找到可用的音频输出", "No audio output available"),
        )
    } else {
        (
            tr("目标设备", "Target device"),
            tr("未找到系统默认设备", "No system default device"),
        )
    }
}

pub(super) fn device_issue(text: &str) -> String {
    if text == forma_audio::sink::STRICT_OUTPUT_ERROR {
        return tr("严格独占已暂停。请检查设备和源格式后重试，或选择共享再播放。", "Strict exclusive playback paused. Check the device and source format, then retry or switch to shared mode.").into();
    }
    if text == forma_audio::sink::DOP_OUTPUT_ERROR {
        return tr("DoP 已暂停。请选择支持该采样率的独占设备，或在声音调校中选「PCM 降采样」后重新打开歌曲。", "DoP paused. Choose an exclusive device that supports this sample rate, or select PCM downsampling in Tuning and reopen the track.").into();
    }
    let lower = text.to_ascii_lowercase();
    if lower.contains("disconnected") || lower.contains("selected device unavailable") {
        tr(
            "所选设备已断开或被禁用。请重新连接，或选择其他设备。",
            "The selected device is disconnected or disabled. Reconnect it or choose another.",
        )
        .to_owned()
    } else if lower.contains("device_in_use") || lower.contains("0x8889000a") {
        tr(
            "设备正在被其他应用占用。",
            "Another app is using this device.",
        )
        .to_owned()
    } else if lower.contains("unsupported_format") || lower.contains("no compatible pcm format") {
        tr(
            "设备未接受请求的音频格式。",
            "The device rejected the requested audio format.",
        )
        .to_owned()
    } else if lower.contains("exclusive_mode_not_allowed") {
        tr(
            "该设备未允许独占访问。",
            "This device does not allow exclusive access.",
        )
        .to_owned()
    } else {
        text.to_owned()
    }
}

fn display_dsp(value: &str) -> std::borrow::Cow<'_, str> {
    if !crate::i18n::wide() || value.is_ascii() {
        return value.into();
    }
    let parts = value
        .split(" · ")
        .map(|part| match part {
            "未启用 DSP" => tr("未启用 DSP", "DSP off"),
            "PEQ(直通)" => tr("PEQ(直通)", "PEQ(Flat)"),
            "PEQ(自定义)" => tr("PEQ(自定义)", "PEQ(Custom)"),
            "PEQ(暖声)" => tr("PEQ(暖声)", "PEQ(Warm)"),
            "PEQ(人声)" => tr("PEQ(人声)", "PEQ(Vocal)"),
            "Crossfeed(标准)" => tr("Crossfeed(标准)", "Crossfeed(Default)"),
            _ => part,
        })
        .collect::<Vec<_>>();
    parts.join(" · ").into()
}

fn reasons(s: &Snapshot) -> Vec<(&'static str, String)> {
    let mut out = Vec::new();
    let route = Route::read(s);
    if let Some(e) = &s.playback_error {
        out.push((tr("音源", "Source"), e.to_string()));
        if route == Route::SourceError {
            return out;
        }
    }
    if route == Route::Reconnecting {
        out.push((
            tr("设备", "Device"),
            tr(
                "正在重新连接，连接完成后更新信号链路。",
                "Reconnecting. The signal path will update when the connection returns.",
            )
            .into(),
        ));
    }
    if let Some(e) = s.output_error.as_deref() {
        out.push((tr("输出", "Output"), device_issue(e)));
    }
    if let Some(e) = s.route.exclusive_error.as_deref() {
        if route == Route::SharedFallback {
            out.push((
                tr("回退", "Fallback"),
                crate::ui_format!(
                    "独占协商失败，已改用共享输出。{}",
                    "Exclusive mode failed. Switched to shared output. {}",
                    device_issue(e)
                ),
            ));
        } else if !s.output_open {
            out.push((tr("独占", "Exclusive"), device_issue(e)));
        }
    }
    if !s.output_open || matches!(route, Route::Failed | Route::Reconnecting) {
        if out.is_empty() {
            out.push((
                tr("待机", "Idle"),
                tr(
                    "播放后显示实际采样率、音量处理和设备协商结果。",
                    "Play a track to see its actual sample rate, gain and output format.",
                )
                .into(),
            ));
        }
        return out;
    }
    if route == Route::Dop {
        out.push((
            tr("直通", "Direct"),
            tr("DoP 使用 PCM 帧封装 DSD，载波频率不代表转换为 PCM。已旁路软件音量和 DSP。", "DoP carries DSD in PCM frames without converting it to PCM. Software volume and DSP are bypassed.").into(),
        ));
        return out;
    }
    if route == Route::Exact {
        out.push((
            tr("直通", "Direct"),
            tr("原采样率独占，精度满足要求，软件音量为 100%，DSP 旁路。起播与定位可能短暂淡入，设备端逐位一致性未验证。", "Exclusive output uses the source rate and sufficient bit depth at 100% software volume with DSP bypassed. Starting or seeking may fade in briefly. Bit-perfect output at the device is unverified.").into(),
        ));
        return out;
    }
    let dsd = s.spec.codec.to_ascii_uppercase().starts_with("DSD");
    if dsd {
        out.push((
            tr("解码", "Decode"),
            tr(
                "当前使用 DSD 转 PCM 路径，后续处理基于转换后的信号。",
                "Forma converts DSD to PCM before further processing.",
            )
            .into(),
        ));
    }
    let rate = s.spec.sample_rate;
    let sink = s.output_rate;
    if s.resampled {
        out.push((
            tr("采样率", "Rate"),
            crate::ui_format!(
                "Forma 将 {} kHz 通过 Sinc 重采样至 {} kHz，以匹配输出格式。",
                "Forma uses sinc resampling to convert {} kHz to {} kHz for the output device.",
                rate_khz(rate),
                rate_khz(sink)
            ),
        ));
    }
    if s.mode == OutputMode::Shared {
        match s.route.mix_format {
            Some((mix, _)) if mix != sink => out.push((
                tr("采样率", "Rate"),
                crate::ui_format!("Forma 提交 {} kHz，Windows 为共享混音转换至 {} kHz。", "Forma supplies {} kHz. Windows converts it to {} kHz for shared mixing.",
                    rate_khz(sink),
                    rate_khz(mix)
                ),
            )),
            Some((mix, _)) => out.push((
                tr("混音", "Mixer"),
                crate::ui_format!("Windows 在 {} kHz 混音。共享模式无法确认逐位直通。", "Windows mixes at {} kHz. Shared mode cannot confirm bit-perfect output.",
                    rate_khz(mix)
                ),
            )),
            None => out.push((
                tr("混音", "Mixer"),
                tr("Windows 负责共享混音。当前没有系统混音格式，无法判断系统是否重采样。", "Windows mixes the audio. The system mix format is unavailable, so resampling cannot be confirmed.").into(),
            )),
        }
    } else if !s.exact_pcm && !dsd {
        out.push((
            tr("精度", "Precision"),
            tr("解码器无法确认源流的整数 PCM 精度，即使独占也无法确认逐位直通。", "The decoder cannot confirm integer PCM precision. Bit-perfect output is uncertain even in exclusive mode.").into(),
        ));
    }
    if s.output_bits > 0 && s.spec.bit_depth > s.output_bits {
        out.push((
            tr("位深", "Bit depth"),
            crate::ui_format!(
                "解码流为 {} bit，协商的输出格式为 {} bit。",
                "Decoded depth is {} bit. The output device negotiated {} bit.",
                s.spec.bit_depth,
                s.output_bits
            ),
        ));
    }
    if let Some(db) = s.comparison_gain_db {
        out.push((
            tr("版本试听", "Compare"),
            crate::ui_format!(
                "响度匹配使用 {db:+.1} dB 数字增益，暂时代替常规响度均衡。",
                "Volume matching temporarily replaces ReplayGain with {db:+.1} dB of digital gain."
            ),
        ));
    }
    if s.dsp_pending {
        out.push((
            "DSP",
            tr(
                "调音切换中，缓冲区里的音频仍在按原设置播放。",
                "Tuning is changing. Buffered audio still uses the previous settings.",
            )
            .into(),
        ));
    } else if s.dsp_active {
        out.push((
            "DSP",
            crate::ui_format!(
                "{} 正在调整音频采样值。",
                "{} is processing the audio samples.",
                display_dsp(&s.dsp_summary)
            ),
        ));
    }
    if gain_changed(s) {
        out.push((
            tr("音量", "Volume"),
            if s.volume == 0. {
                tr(
                    "软件静音，输出采样值归零。",
                    "Software mute sets all output samples to zero.",
                )
                .into()
            } else {
                crate::ui_format!(
                    "软件音量为 {:.1}%，对 PCM 应用了数字增益。",
                    "Software volume is {:.1}%. Digital gain is applied to PCM.",
                    100. * s.volume
                )
            },
        ));
    }
    out
}

impl AppState {
    pub(super) fn output_endpoint(&self) -> (&'static str, &str) {
        endpoint(
            &self.snap,
            self.output_list.as_ref(),
            self.audio_output.device_id.as_deref(),
            self.output_list_error.is_some(),
        )
    }

    pub(crate) fn render_signal_path(&self, header_action: Option<AnyElement>) -> AnyElement {
        let p = self.palette();
        let s = &self.snap;
        let route = Route::read(s);
        let color = route.color(p);
        let has_track = !s.track.as_os_str().is_empty() && self.snapshot_matches_track(s);
        let live = s.output_open
            && !s.output_reconnecting
            && s.output_error.is_none()
            && route != Route::SourceError;
        let codec = s.spec.codec.to_ascii_uppercase();
        let src = if !has_track {
            if self.selected.is_some() || self.now_online.is_some() || self.pending_online.is_some()
            {
                tr("等待载入音源", "Waiting for the source").to_owned()
            } else {
                tr("未选择曲目", "No track selected").to_owned()
            }
        } else if codec.is_empty() {
            tr("未读取到音频格式", "Audio format unavailable").to_owned()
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
        let src = if !has_track {
            src
        } else if let Some(now) = &self.now_online {
            let provider = now
                .provider
                .as_deref()
                .map(crate::catalog::short)
                .unwrap_or(tr("在线", "Online"));
            if self.playing_download {
                crate::ui_format!(
                    "{provider} · 离线文件 · {src}",
                    "{provider} · Offline · {src}"
                )
            } else {
                crate::ui_format!(
                    "{provider} · 取流档位 {} · 实际解码 {src}",
                    "{provider} · Requested {} · Decoded {src}",
                    self.now_quality
                )
            }
        } else {
            crate::ui_format!("本地文件 · {src}", "Local file · {src}")
        };
        let decode = if route == Route::SourceError {
            tr("等待重试", "Waiting to retry").to_owned()
        } else if !has_track {
            tr("等待音频流", "Waiting for audio").to_owned()
        } else if s.output_error.as_deref() == Some(forma_audio::sink::DOP_OUTPUT_ERROR) {
            tr("DSD · DoP 输出已暂停", "DSD · DoP paused").into()
        } else if s.dsd_dop {
            tr("原生 DSD · DoP v1.1", "Native DSD · DoP v1.1").into()
        } else if codec.starts_with("DSD") && !live {
            tr("DSD · 等待确认输出格式", "DSD · Waiting for output format").into()
        } else if codec.starts_with("DSD") {
            format!("DSD → PCM · {}", source_resolution(&s.spec))
        } else if s.exact_pcm {
            tr("PCM · 已确认源流精度", "PCM · Source precision confirmed").into()
        } else {
            "32-bit Float".into()
        };
        let dsp = if !live {
            tr("等待连接", "Waiting to connect").into()
        } else if s.dsd_dop {
            tr("旁路 DSP 与软件音量", "DSP and software volume bypassed").into()
        } else {
            let summary = display_dsp(&s.dsp_summary);
            let mode = if s.dsp_pending {
                tr("调音切换中", "Switching tuning")
            } else if s.dsp_active {
                summary.as_ref()
            } else {
                tr("DSP 旁路", "DSP bypassed")
            };
            let suffix = if s.resampled {
                tr(" · 应用重采样", " · Resampled by Forma")
            } else {
                ""
            };
            if let Some(db) = s.comparison_gain_db {
                crate::ui_format!(
                    "版本试听 · 数字增益 {db:+.1} dB · {mode} · 音量 {:.0}%{suffix}",
                    "Compare · Gain {db:+.1} dB · {mode} · Volume {:.0}%{suffix}",
                    100. * s.volume
                )
            } else {
                crate::ui_format!(
                    "{mode} · 音量 {:.0}%{suffix}",
                    "{mode} · Volume {:.0}%{suffix}",
                    100. * s.volume
                )
            }
        };
        let sink = if !live {
            tr("等待打开设备", "Opening device").into()
        } else {
            let kind = if s.mode == OutputMode::Exclusive {
                tr("独占", "Exclusive")
            } else {
                tr("共享", "Shared")
            };
            format!(
                "WASAPI {kind} · {} kHz / {} bit",
                rate_khz(s.output_rate),
                s.output_bits
            )
        };
        let timing = if !live {
            tr("等待有效输出", "Waiting for output").to_owned()
        } else {
            let endpoint = match s.device_buffered {
                Some(secs) => {
                    crate::ui_format!("设备缓冲 {:.1} ms", "Device buffer {:.1} ms", secs * 1000.)
                }
                None => tr(
                    "设备缓冲未知，按提交进度估算",
                    "Device buffer unknown. Timing estimated from submitted audio.",
                )
                .to_owned(),
            };
            crate::ui_format!(
                "预读 {:.0} ms · {endpoint} · 累计欠载 {} 次",
                "Read-ahead {:.0} ms · {endpoint} · Underruns {}",
                s.buffered * 1000.,
                s.underruns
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
            (tr("音源", "Source"), src, has_track),
            (tr("解码", "Decode"), decode, has_track),
            (tr("处理", "Processing"), dsp, live),
            (tr("输出", "Output"), sink, live),
            (tr("时钟", "Timing"), timing, live),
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
            .relative()
            .p(px(15.))
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(forma_ui::instrument_panel(
                p, RadiusScale::TILE, self.surfaces.get(SurfaceTarget::Settings),
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .flex_wrap()
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(if crate::i18n::wide() { 112. } else { 75. }))
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(p.text))
                            .child(if live && !s.playing {
                                tr("暂停前的信号链路", "Signal path before pause")
                            } else {
                                tr("信号链路", "Signal path")
                            }),
                    )
                    .child(
                        div()
                            .px(px(8.))
                            .py(px(3.))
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
            .child(
                div()
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(p.text))
                    .child(tr("音频经过了哪些处理？", "How is the audio processed?")),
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
                            .w(px(if crate::i18n::wide() { 72. } else { 42. }))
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
    fn diagnostics_export_only_known_fields_and_never_claim_an_unopened_endpoint() {
        let mut s = fixture();
        s.track = "PRIVATE_TOKEN.music".into();
        s.route.endpoint = Some("PRIVATE_TOKEN".into());
        s.route.exclusive_error = Some("PRIVATE_TOKEN".into());
        s.spec.codec = "PRIVATE_TOKEN".into();
        s.dsp_summary = "PRIVATE_TOKEN".into();
        s.output_open = false;
        s.output_error = Some("https://example.invalid/?token=PRIVATE_TOKEN".into());
        let prefs = forma_audio::OutputPreferences {
            device_id: Some("PRIVATE_TOKEN".into()),
            mode: OutputMode::Exclusive,
            strict_exclusive: true,
            ..Default::default()
        };
        let report = diagnostics::report(&s, &prefs, Some("device_disconnected"));
        let text = serde_json::to_string(&report).unwrap();
        assert!(!text.contains("PRIVATE_TOKEN") && !text.contains("example.invalid"));
        assert_eq!(report["requested"]["mode"], "strict_exclusive");
        assert!(report["actual"].is_null());
        assert_eq!(report["last_error"], "device_disconnected");
        assert_eq!(report["error"], "output_error");
        s.output_error = None;
        s.output_open = true;
        s.mode = OutputMode::Shared;
        s.spec.codec = "FLAC".into();
        let report = diagnostics::report(&s, &prefs, None);
        assert_eq!(report["actual"]["mode"], "shared");
        assert_eq!(report["source"]["codec"], "FLAC");
        assert_eq!(report["requested"]["pinned"], true);
        assert_eq!(report["hardware_verified"], false);
    }

    #[test]
    fn strict_output_error_prompts_explicit_recovery() {
        let mut s = fixture();
        s.output_open = false;
        s.playing = false;
        s.output_error = Some(forma_audio::sink::STRICT_OUTPUT_ERROR.into());
        let message = device_issue(&s.output_error.as_deref().unwrap());
        assert!(
            message.contains("严格独占") && message.contains("重试") && message.contains("共享")
        );
        assert_eq!(Route::read(&s), Route::Failed);
        assert!(
            !reasons(&s)
                .iter()
                .any(|(_, line)| line.contains("已改用共享"))
        );
    }

    #[test]
    fn eligible_route_does_not_claim_verified_bit_perfect_audio() {
        let mut s = fixture();
        s.bit_perfect = true;
        s.exact_pcm = true;
        s.mode = OutputMode::Exclusive;
        assert!(Route::read(&s).label().contains("条件"));
        assert!(reasons(&s).iter().any(|(_, text)| text.contains("未验证")));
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
    fn endpoint_follows_the_default_on_pause_but_reports_the_live_stream_while_playing() {
        let mut s = fixture();
        s.route.endpoint = Some("蓝牙耳机".into());
        let mut list = forma_audio::OutputDeviceList {
            devices: vec![
                forma_audio::OutputDevice {
                    id: "usb".into(),
                    name: "扬声器".into(),
                },
                forma_audio::OutputDevice {
                    id: "builtin".into(),
                    name: "扬声器".into(),
                },
                forma_audio::OutputDevice {
                    id: "bt".into(),
                    name: "蓝牙耳机".into(),
                },
            ],
            default_id: Some("builtin".into()),
        };
        assert_eq!(list.target(None).unwrap().id, "builtin");
        s.playing = true;
        assert_eq!(
            endpoint(&s, Some(&list), None, false),
            ("当前输出", "蓝牙耳机")
        );
        s.playing = false;
        assert_eq!(
            endpoint(&s, Some(&list), None, false),
            ("目标设备", "扬声器")
        );
        assert_eq!(endpoint(&s, Some(&list), Some("bt"), false).1, "蓝牙耳机");
        assert_eq!(
            endpoint(&s, Some(&list), Some("offline"), false).1,
            "指定设备未连接"
        );
        s.playing = true;
        s.output_reconnecting = true;
        assert_eq!(endpoint(&s, Some(&list), None, false).1, "扬声器");
        list.default_id = None;
        assert_eq!(
            endpoint(&s, Some(&list), None, false).1,
            "未找到系统默认设备"
        );
        list.devices.clear();
        assert_eq!(
            endpoint(&s, Some(&list), None, false).1,
            "未找到可用的音频输出"
        );
        assert_eq!(endpoint(&s, None, None, true).1, "无法读取设备列表");
    }

    #[test]
    fn refused_dop_is_not_reported_as_shared_or_passthrough() {
        let mut s = fixture();
        s.output_open = false;
        s.dsd_dop = true;
        s.output_error = Some(forma_audio::sink::DOP_OUTPUT_ERROR.into());
        assert_eq!(Route::read(&s), Route::Failed);
        assert!(reasons(&s)[0].1.contains("DoP 已暂停"));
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

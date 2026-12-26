//! Shareable output diagnostics. Only known enums and numerical properties
//! cross the boundary. Never serialize a snapshot or a driver message.
use super::*;
use forma_audio::OutputPreferences;
use serde_json::{Value, json};
use std::io::Write;

fn error_kind(detail: &str) -> &'static str {
    match detail {
        forma_audio::sink::DOP_OUTPUT_ERROR => "dop_blocked",
        forma_audio::sink::STRICT_OUTPUT_ERROR => "strict_exclusive_blocked",
        _ => {
            let lower = detail.to_ascii_lowercase();
            if lower.contains("disconnected") || lower.contains("selected device unavailable") {
                "device_disconnected"
            } else if lower.contains("device_in_use") || lower.contains("0x8889000a") {
                "device_busy"
            } else if lower.contains("unsupported_format")
                || lower.contains("no compatible pcm format")
            {
                "unsupported_format"
            } else if lower.contains("exclusive_mode_not_allowed") {
                "exclusive_disabled"
            } else if lower.contains("sinc ") {
                "converter_error"
            } else {
                "output_error"
            }
        }
    }
}

fn codec(name: &str) -> &'static str {
    match name {
        "FLAC" => "FLAC",
        "ALAC" => "ALAC",
        "OPUS" => "OPUS",
        "VORBIS" => "VORBIS",
        "MP3" => "MP3",
        "MP2" => "MP2",
        "AAC" => "AAC",
        "WAVPACK" => "WAVPACK",
        _ if name.starts_with("DSD") => "DSD",
        _ if name.starts_with("PCM") => "PCM",
        _ => "unknown",
    }
}

fn current_error(s: &Snapshot) -> Option<&'static str> {
    if s.playback_error.is_some() {
        return Some("source_error");
    }
    s.output_error
        .as_deref()
        .map(error_kind)
        .or_else(|| s.route.exclusive_error.as_deref().map(error_kind))
}

pub(super) fn report(
    s: &Snapshot,
    preferences: &OutputPreferences,
    last_error: Option<&'static str>,
) -> Value {
    let mode = if preferences.requires_exclusive() {
        "strict_exclusive"
    } else if preferences.mode == OutputMode::Exclusive {
        "prefer_exclusive"
    } else {
        "shared"
    };
    let live = s.output_open
        && !s.output_reconnecting
        && s.output_error.is_none()
        && s.playback_error.is_none()
        && !s.track.as_os_str().is_empty();
    json!({
        "schema": 1, "app_version": env!("CARGO_PKG_VERSION"), "platform": std::env::consts::OS,
        "playing": s.playing, "waiting_for_data": s.stream_waiting, "reconnecting": s.output_reconnecting,
        "source": {
            "codec": codec(&s.spec.codec), "rate_hz": s.spec.sample_rate,
            "bits": (s.spec.bit_depth != 0).then_some(s.spec.bit_depth),
            "channels": s.spec.channels, "exact_pcm": s.exact_pcm,
        },
        "requested": {
            "mode": mode, "pinned": preferences.device_id.is_some(), "sinc": preferences.app_resample,
        },
        "actual": live.then(|| json!({
            "mode": if s.mode == OutputMode::Shared { "shared" } else { "exclusive" },
            "rate_hz": s.output_rate, "bits": s.output_bits, "app_resampled": s.resampled,
            "mix_rate_hz": s.route.mix_format.map(|v| v.0), "mix_bits": s.route.mix_format.map(|v| v.1),
            "dop": s.dsd_dop, "dsp": s.dsp_active, "dsp_pending": s.dsp_pending, "software_volume": s.volume,
            "passthrough_eligible": s.bit_perfect, "padding_ms": s.device_buffered.map(|sec| sec * 1000.),
        })),
        "hardware_verified": false, "buffered_ms": s.buffered * 1000., "underruns": s.underruns,
        "error": current_error(s), "last_error": last_error,
    })
}

fn save(path: &std::path::Path, report: &Value) -> Result<(), &'static str> {
    let data = serde_json::to_vec_pretty(report).map_err(|_| crate::i18n::text("无法生成诊断文件", "Can’t generate the report"))?;
    let mut file = std::fs::File::create_new(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::AlreadyExists => crate::i18n::text("同名文件已存在，请换个文件名", "File already exists. Choose another name."),
        _ => crate::i18n::text("无法创建文件，请检查保存位置", "Can’t create the file. Check the destination."),
    })?;
    file.write_all(&data)
        .and_then(|_| file.sync_all())
        .map_err(|_| crate::i18n::text("写入诊断文件失败", "Can’t save the report"))
}

impl AppState {
    pub(crate) fn remember_audio_issue(&mut self, playback: &Snapshot) {
        if let Some(issue) = current_error(playback) {
            self.last_audio_issue = Some(issue);
        }
    }

    pub(crate) fn export_audio_diagnostics(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let report = report(
            &self.engine.snapshot(),
            &self.audio_output,
            self.last_audio_issue,
        );
        let folder = std::env::var_os("USERPROFILE")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let picker = cx.prompt_for_new_path(&folder, Some("Forma-audio.json"));
        cx.spawn_in(window, async move |weak, cx| {
            let Ok(Ok(Some(mut path))) = picker.await else {
                return;
            };
            if !path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
            {
                path.as_mut_os_string().push(".json");
            }
            let result = cx
                .background_executor()
                .spawn(async move { save(&path, &report) })
                .await;
            let _ = weak.update(cx, |s, cx| match result {
                Ok(()) => s.show_toast(crate::i18n::text("已在本地保存脱敏音频诊断", "Saved an anonymized audio report locally"), s.palette().accent, cx),
                Err(error) => s.show_toast(error, s.palette().error, cx),
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn export_preserves_existing_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("report.json");
        save(&path, &json!({"schema": 1})).unwrap();
        assert!(save(&path, &json!({"schema": 2})).is_err());
        assert_eq!(
            serde_json::from_slice::<Value>(&std::fs::read(path).unwrap()).unwrap()["schema"],
            1
        );
    }
}

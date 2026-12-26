//! Device banks follow the explicit output selection. The system-default choice
//! has its own bank, so Windows notifications never classify a new physical
//! device by a transient or duplicate display name.
//!
//! The selected profile always lives in the existing DSP and output settings.
//! Store only inactive profiles here. This keeps legacy settings authoritative
//! and saves the live state and all banks together in a single ordered write.
use super::*;
use forma_audio::{
    CrossfeedMode, DsdMode, DspConfig, OutputMode, OutputPreferences, ReplayGainMode,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const LABELS: [&str; 5] = ["日常", "耳机 A", "耳机 B", "桌面音箱", "USB DAC"];
const COUNT: usize = LABELS.len();
fn profile_label(index: usize) -> &'static str {
    const EN: [&str; COUNT] = ["Everyday", "Headphones A", "Headphones B", "Speakers", "USB DAC"];
    crate::i18n::text(LABELS[index], EN[index])
}

#[derive(Default, Serialize, Deserialize)]
pub(super) struct DeviceProfiles(BTreeMap<String, Bank>);

#[derive(Default, Serialize, Deserialize)]
struct Bank {
    selected: usize,
    names: [Option<String>; COUNT],
    saved: [Option<Profile>; COUNT],
}

// No application volume, system volume or mute state belongs to a profile.
#[derive(Serialize, Deserialize)]
struct Profile {
    exclusive: bool,
    #[serde(default)]
    strict_exclusive: bool,
    #[serde(default)]
    app_resample: bool,
    eq: bool,
    preset: String,
    preamp: f32,
    bands: String,
    crossfeed: String,
    replay_gain: String,
    prevent_clipping: bool,
    dsd: String,
}

impl Profile {
    fn capture(output: &OutputPreferences, dsp: &DspConfig) -> Self {
        Self {
            exclusive: output.mode == OutputMode::Exclusive,
            strict_exclusive: output.requires_exclusive(),
            app_resample: output.app_resample,
            eq: dsp.peq_enabled,
            preset: dsp.peq_preset_name.clone(),
            preamp: dsp.preamp_db,
            bands: dsp.encode_bands(),
            crossfeed: dsp.crossfeed.id().into(),
            replay_gain: dsp.replay_gain.id().into(),
            prevent_clipping: dsp.rg_prevent_clipping,
            dsd: dsp.dsd_mode.id().into(),
        }
    }

    fn restore(self) -> (OutputPreferences, DspConfig) {
        let bands = DspConfig::decode_bands(&self.bands);
        if !self.preamp.is_finite()
            || bands.iter().any(|b| {
                !(1.0..48_000.0).contains(&b.freq) || !b.gain_db.is_finite() || !b.q.is_finite()
            })
        {
            return (OutputPreferences::default(), DspConfig::default());
        }
        let mode = if self.exclusive {
            OutputMode::Exclusive
        } else {
            OutputMode::Shared
        };
        let dsp = DspConfig {
            peq_enabled: self.eq,
            peq_preset_name: self.preset.replace(['\n', '\r'], " "),
            preamp_db: self.preamp.clamp(-24., 12.),
            bands,
            crossfeed: CrossfeedMode::from_id(&self.crossfeed),
            replay_gain: ReplayGainMode::from_id(&self.replay_gain),
            rg_prevent_clipping: self.prevent_clipping,
            dsd_mode: DsdMode::from_id(&self.dsd),
        };
        (
            OutputPreferences {
                mode,
                device_id: None,
                strict_exclusive: self.exclusive && self.strict_exclusive,
                app_resample: self.app_resample,
            },
            dsp,
        )
    }
}

fn valid_name(name: &str) -> bool {
    !name.is_empty() && name.chars().count() <= 12 && !name.chars().any(char::is_control)
}

impl DeviceProfiles {
    pub(super) fn decode(raw: &str) -> Self {
        let mut banks: Self = serde_json::from_str(raw).unwrap_or_default();
        banks.0.retain(|_, bank| bank.selected < COUNT);
        for bank in banks.0.values_mut() {
            for name in &mut bank.names {
                if name.as_deref().is_some_and(|n| !valid_name(n)) {
                    *name = None;
                }
            }
        }
        banks
    }

    pub(super) fn write_settings(&self, settings: &mut String) {
        if !self.0.is_empty()
            && let Ok(encoded) = serde_json::to_string(self)
        {
            settings.push_str("device_profiles_v1=");
            settings.push_str(&encoded);
            settings.push('\n');
        }
    }

    fn selected(&self, device: Option<&str>) -> usize {
        self.0
            .get(device.unwrap_or_default())
            .map_or(0, |b| b.selected)
    }

    fn label(&self, device: Option<&str>, index: usize) -> &str {
        self.0
            .get(device.unwrap_or_default())
            .and_then(|b| b.names[index].as_deref())
            .unwrap_or_else(|| profile_label(index))
    }

    fn rename(&mut self, device: Option<&str>, input: &str) -> Result<(), &'static str> {
        let name = input.trim();
        let selected = self.selected(device);
        if !name.is_empty() && !valid_name(name) {
            return Err(crate::i18n::text("档案名最多 12 个字，请使用单行文字", "Use a single line of up to 12 characters."));
        }
        let label = if name.is_empty() {
            profile_label(selected)
        } else {
            name
        };
        if (0..COUNT).any(|i| i != selected && self.label(device, i).eq_ignore_ascii_case(label)) {
            return Err(crate::i18n::text("这台设备已有同名档案", "A profile with this name already exists for this device."));
        }
        let bank = self
            .0
            .entry(device.unwrap_or_default().to_owned())
            .or_default();
        bank.names[selected] = (label != profile_label(selected)).then(|| label.to_owned());
        Ok(())
    }

    fn switch(
        &mut self,
        current: &OutputPreferences,
        dsp: &DspConfig,
        device: Option<String>,
        slot: Option<usize>,
    ) -> Option<(OutputPreferences, DspConfig)> {
        let index = slot.unwrap_or_else(|| self.selected(device.as_deref()));
        if index >= COUNT
            || (current.device_id == device && index == self.selected(device.as_deref()))
        {
            return None;
        }
        let previous = self
            .0
            .entry(current.device_id.clone().unwrap_or_default())
            .or_default();
        previous.saved[previous.selected] = Some(Profile::capture(current, dsp));
        let next = self
            .0
            .entry(device.clone().unwrap_or_default())
            .or_default();
        next.selected = index;
        let (mut output, next_dsp) = next.saved[index]
            .take()
            .map(Profile::restore)
            .unwrap_or_default();
        output.device_id = device;
        Some((output, next_dsp))
    }
}

impl AppState {
    pub(crate) fn device_profile_names(&self) -> (usize, [&str; COUNT]) {
        let id = self.audio_output.device_id.as_deref();
        (
            self.device_profiles.selected(id),
            std::array::from_fn(|i| self.device_profiles.label(id, i)),
        )
    }

    pub(crate) fn active_device_profile(&self) -> &str {
        let id = self.audio_output.device_id.as_deref();
        self.device_profiles
            .label(id, self.device_profiles.selected(id))
    }

    pub(crate) fn rename_device_profile(&mut self, name: &str, cx: &mut Context<Self>) {
        if let Err(error) = self
            .device_profiles
            .rename(self.audio_output.device_id.as_deref(), name)
        {
            self.show_toast(error, self.palette().accent, cx);
            return;
        }
        self.profile_name_input = None;
        self.save_settings();
        cx.notify();
    }

    pub(crate) fn select_output_device(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        if id == self.audio_output.device_id {
            self.apply_audio_output(cx);
        } else {
            self.switch_device_profile(id, None, cx);
        }
    }

    pub(crate) fn select_device_profile(&mut self, slot: usize, cx: &mut Context<Self>) {
        self.switch_device_profile(self.audio_output.device_id.clone(), Some(slot), cx);
    }

    fn switch_device_profile(
        &mut self,
        id: Option<String>,
        slot: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        let Some((output, dsp)) =
            self.device_profiles
                .switch(&self.audio_output, &self.dsp, id, slot)
        else {
            return;
        };
        self.profile_name_input = None;
        let reopen = output != self.audio_output;
        self.audio_output = output;
        // Existing DSP path updates the graphs, engine and settings together.
        self.set_dsp(dsp, cx);
        if reopen {
            self.engine.configure_output(self.audio_output.clone());
        }
        self.show_toast(
            crate::ui_format!("已切换档案 · {}", "Profile · {}", self.active_device_profile()),
            self.palette().accent,
            cx,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;

    fn headphone_tuning() -> DspConfig {
        DspConfig {
            crossfeed: CrossfeedMode::CMoy,
            replay_gain: ReplayGainMode::Album,
            rg_prevent_clipping: false,
            dsd_mode: DsdMode::PcmOnly,
            ..DspConfig::preset_harman()
        }
    }

    fn reload(profiles: &DeviceProfiles) -> DeviceProfiles {
        let mut text = String::new();
        profiles.write_settings(&mut text);
        assert_eq!(text.lines().count(), 1);
        assert!(!text.contains("volume"));
        DeviceProfiles::decode(text.trim().strip_prefix("device_profiles_v1=").unwrap())
    }

    #[test]
    fn output_options_are_per_device_and_legacy_exclusive_allows_fallback() {
        let legacy = parse_settings("audio_mode=exclusive\naudio_device=USB-1\nvolume=0.215\n");
        assert_eq!(legacy.audio_output.mode, OutputMode::Exclusive);
        assert!(!legacy.audio_output.requires_exclusive() && !legacy.audio_output.app_resample);
        let strict = parse_settings(
            "audio_mode=exclusive\naudio_device=USB-1\naudio_strict=1\naudio_resample=sinc\nvolume=0.215\n",
        );
        assert!(strict.audio_output.requires_exclusive() && strict.audio_output.app_resample);
        assert_eq!(strict.volume, legacy.volume);
        let mut profiles = DeviceProfiles::default();
        let (default, _) = profiles
            .switch(&strict.audio_output, &strict.dsp, None, None)
            .unwrap();
        assert_eq!(default, OutputPreferences::default());
        let (restored, _) = reload(&profiles)
            .switch(&default, &legacy.dsp, Some("USB-1".into()), None)
            .unwrap();
        assert_eq!(restored, strict.audio_output);
    }

    #[test]
    fn two_headphones_on_one_dac_keep_settings_and_custom_names_across_restart() {
        let mut profiles = DeviceProfiles::default();
        let dac = Some("USB=1".to_string());
        let mut output = OutputPreferences {
            device_id: dac.clone(),
            mode: OutputMode::Shared,
            ..Default::default()
        };
        let legacy = DspConfig::preset_warm();
        let (_, default_a) = profiles
            .switch(&output, &legacy, dac.clone(), Some(1))
            .unwrap();
        assert_eq!(default_a, DspConfig::default());
        profiles.rename(dac.as_deref(), "  森林  ").unwrap();
        output.mode = OutputMode::Exclusive;
        let a = headphone_tuning();
        let (output, default_b) = profiles.switch(&output, &a, dac.clone(), Some(2)).unwrap();
        assert_eq!(output.mode, OutputMode::Shared);
        assert_eq!(default_b, DspConfig::default());
        assert!(profiles.rename(dac.as_deref(), "森林").is_err());
        profiles.rename(dac.as_deref(), "入耳").unwrap();
        let b = DspConfig::preset_vocal();
        let mut loaded = reload(&profiles);
        assert_eq!(loaded.selected(dac.as_deref()), 2);
        assert_eq!(loaded.label(dac.as_deref(), 1), "森林");
        assert_eq!(loaded.label(dac.as_deref(), 2), "入耳");
        let (output, actual_a) = loaded.switch(&output, &b, dac.clone(), Some(1)).unwrap();
        assert_eq!(actual_a, a);
        assert_eq!(output.mode, OutputMode::Exclusive);
        let (output, actual_b) = loaded
            .switch(&output, &actual_a, dac.clone(), Some(2))
            .unwrap();
        assert_eq!(actual_b, b);
        assert_eq!(output.mode, OutputMode::Shared);
        let (_, actual_legacy) = loaded.switch(&output, &actual_b, dac, Some(0)).unwrap();
        assert_eq!(actual_legacy, legacy);
    }

    #[test]
    fn explicit_outputs_and_follow_system_have_separate_banks() {
        let mut profiles = DeviceProfiles::default();
        let dac = Some("dac".to_string());
        let speakers = Some("speakers".to_string());
        let system = OutputPreferences::default();
        let system_dsp = DspConfig::preset_vocal();
        let (output, neutral) = profiles
            .switch(&system, &system_dsp, dac.clone(), None)
            .unwrap();
        assert_eq!(neutral, DspConfig::default());
        let (mut output, _) = profiles
            .switch(&output, &neutral, dac.clone(), Some(4))
            .unwrap();
        output.mode = OutputMode::Exclusive;
        let dac_dsp = headphone_tuning();
        let (output, neutral) = profiles
            .switch(&output, &dac_dsp, speakers.clone(), None)
            .unwrap();
        assert_eq!(output.mode, OutputMode::Shared);
        assert_eq!(neutral, DspConfig::default());
        let (output, _) = profiles
            .switch(&output, &neutral, speakers.clone(), Some(3))
            .unwrap();
        let speaker_dsp = DspConfig::preset_warm();
        let (output, actual) = profiles.switch(&output, &speaker_dsp, None, None).unwrap();
        assert_eq!(actual, system_dsp);
        let mut loaded = reload(&profiles);
        let (output, actual) = loaded.switch(&output, &actual, dac.clone(), None).unwrap();
        assert_eq!(actual, dac_dsp);
        assert_eq!(output.mode, OutputMode::Exclusive);
        assert_eq!(loaded.selected(dac.as_deref()), 4);
        let (_, actual) = loaded
            .switch(&output, &actual, speakers.clone(), None)
            .unwrap();
        assert_eq!(actual, speaker_dsp);
        assert_eq!(loaded.selected(speakers.as_deref()), 3);
    }

    #[test]
    fn invalid_input_cannot_destroy_active_tuning_or_inject_another_setting() {
        let mut profiles = DeviceProfiles::decode("not valid JSON");
        let output = OutputPreferences::default();
        assert!(
            profiles
                .switch(&output, &headphone_tuning(), None, Some(COUNT))
                .is_none()
        );
        assert!(
            profiles
                .switch(&output, &headphone_tuning(), None, Some(0))
                .is_none()
        );
        assert!(profiles.rename(None, "A\nvolume=1").is_err());
        assert!(profiles.rename(None, "0123456789012").is_err());
        profiles.rename(None, "A = B").unwrap();
        let mut loaded = reload(&profiles);
        assert_eq!(loaded.label(None, 0), "A = B");
        loaded.rename(None, " ").unwrap();
        assert_eq!(loaded.label(None, 0), LABELS[0]);
        loaded.0.get_mut("").unwrap().selected = usize::MAX;
        assert_eq!(reload(&loaded).selected(None), 0);
    }

    #[gpui::test]
    fn profile_changes_apply_dsp_without_touching_volume_or_unmuting(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let app = cx.new(|cx| AppState::new(cx, dir.path().to_owned()));
        app.update(cx, |s, cx| {
            s.snap.volume = 0.18;
            s.set_dsp(headphone_tuning(), cx);
            s.select_output_device(Some("mock DAC".into()), cx);
            assert_eq!(s.audio_output.mode, OutputMode::Shared);
            assert_eq!(s.snap.volume, 0.18);
            assert_eq!(s.dsp, DspConfig::default());
            s.select_device_profile(1, cx);
            s.set_dsp(DspConfig::preset_vocal(), cx);
            s.rename_device_profile("开放式", cx);
            s.toggle_mute(cx);
            s.select_device_profile(2, cx);
            s.set_dsp(DspConfig::preset_warm(), cx);
            s.select_device_profile(1, cx);
            assert_eq!(s.dsp, DspConfig::preset_vocal());
            assert_eq!(s.active_device_profile(), "开放式");
            s.select_output_device(None, cx);
            assert_eq!(s.dsp, headphone_tuning());
            assert_eq!(s.snap.volume, 0.);
            assert_eq!(s.muted_volume, Some(0.18));
        });
    }
}

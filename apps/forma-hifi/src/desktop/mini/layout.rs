//! The native popup is clipped to W × H even when the backing viewport is
//! larger. Keep the drag surface and transport hit targets fixed for all locales.
use super::*;
use forma_ui::TimedTransition;
use gpui::TextRun;

pub(super) const PAD: f32 = 14.;
pub(super) const COVER: f32 = 54.;
pub(super) const ART_RADIUS: f32 = 12.;
pub(super) const TOP_KEY: f32 = 30.;
pub(super) const TOP_GAP: f32 = 2.;
pub(super) const COVER_GAP: f32 = 11.;
pub(super) const TOOLS_W: f32 = 3. * TOP_KEY + 2. * TOP_GAP;
pub(super) const TITLE_W: f32 = W - 2. * PAD - COVER - COVER_GAP - TOP_GAP - TOOLS_W;
pub(super) const PLAY: f32 = 40.;
pub(super) const KEY: f32 = 34.;
pub(super) const VOLUME: f32 = 98.;
pub(super) const LEVEL_W: f32 = 33.;
pub(super) const TRANSPORT_GAP: f32 = 6.;
pub(super) const LIKE_GAP: f32 = 12.;
pub(super) const VOLUME_GAP: f32 = 2.;
pub(super) const RAIL_H: f32 = 32.;
pub(super) const CLOCK_GAP: f32 = 5.;
// MediaScrubber has a 1 px focus border and an inset of 7 px on both ends.
pub(super) const RAIL_INSET: f32 = 8.;

pub(super) fn metadata(value: String) -> String {
    let invalid = |ch: char| ch.is_control() || matches!(ch, '\u{2028}' | '\u{2029}');
    if value.trim().len() == value.len() && !value.chars().any(invalid) {
        return value;
    }
    value
        .split(|ch: char| ch.is_whitespace() || invalid(ch))
        .filter(|piece| !piece.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

#[derive(Clone, Copy, Default)]
pub(super) enum Title {
    #[default]
    Regular,
    Compact,
    TwoLines,
}

impl Title {
    pub(super) fn size(self) -> f32 {
        match self {
            Self::Regular => 16.,
            Self::Compact => 14.5,
            Self::TwoLines => 13.75,
        }
    }
}

// Scrubbing and material highlights can invalidate the window at pointer
// frequency. Re-measure only when the actual label or its typeface changes.
#[derive(Default)]
pub(super) struct TitleMeasure {
    previous: Option<(String, gpui::Font, f32, Title)>,
}

impl TitleMeasure {
    pub(super) fn measure(&mut self, title: &str, window: &Window) -> Title {
        if title.is_empty() {
            return Title::Regular;
        }
        if title.len() > 400 {
            return Title::TwoLines;
        }
        let mut font = window.text_style().font();
        font.weight = FontWeight::SEMIBOLD;
        let scale = window.scale_factor();
        if let Some((label, face, dpi, style)) = &self.previous
            && label == title
            && *face == font
            && *dpi == scale
        {
            return *style;
        }
        let run = TextRun {
            len: title.len(),
            font: font.clone(),
            ..Default::default()
        };
        let label = gpui::SharedString::from(title.to_owned());
        let style = [Title::Regular, Title::Compact]
            .into_iter()
            .find(|style| {
                window
                    .text_system()
                    .shape_line(
                        label.clone(),
                        px(style.size()),
                        std::slice::from_ref(&run),
                        None,
                    )
                    .width()
                    <= px(TITLE_W - 1.)
            })
            .unwrap_or(Title::TwoLines);
        self.previous = Some((title.to_owned(), font, scale, style));
        style
    }
}

// Reserve the same space on both sides throughout a seek. Long sets and
// audiobooks should not move the pointer's target when an hour rolls over.
pub(super) fn stamp_width(duration: f32) -> f32 {
    if duration >= 360_000. {
        62.
    } else if duration >= 36_000. {
        54.
    } else if duration >= 3_600. {
        48.
    } else {
        36.
    }
}

pub(super) fn stamp(seconds: f32, duration: f32) -> String {
    if duration < 3600. {
        return clock(f64::from(seconds));
    }
    let total = seconds.max(0.) as u64;
    format!("{}:{:02}:{:02}", total / 3600, total / 60 % 60, total % 60)
}

pub(super) fn inspect_time(point: forma_ui::ScrubPoint, duration: f32) -> String {
    let time = point.seconds.clamp(0., duration);
    let stamp = stamp(time, duration);
    if point.fine {
        format!("{stamp}.{} ×0.1", (time.fract() * 10.) as u8)
    } else {
        stamp
    }
}

// Only request frames until a transport state change has settled. Opening
// the card should respect the already visible play state on its first frame.
#[derive(Default)]
pub(super) struct Motion {
    pub(super) play: TimedTransition,
    pub(super) mute: TimedTransition,
    pub(super) song: TimedTransition,
    initialized: bool,
    last: Option<Instant>,
}

impl Motion {
    pub(super) fn update(
        &mut self,
        now: Instant,
        playing: bool,
        muted: bool,
        changed: bool,
        reduced: bool,
    ) -> bool {
        let dt = self.last.map_or(1. / 120., |last| {
            now.saturating_duration_since(last).as_secs_f32().min(0.05)
        });
        let instant = reduced || !self.initialized;
        self.initialized = true;
        if changed {
            self.song = TimedTransition::default();
        }
        let moving = self.play.step(playing, 0.18, dt, instant)
            | self.mute.step(muted, 0.16, dt, instant)
            | self.song.step(true, 0.20, dt, instant);
        self.last = moving.then_some(now);
        moving
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_locale_metadata_and_long_clocks_fit_the_same_popup() {
        assert!(TITLE_W >= 190.);
        let buttons = 4. * KEY + PLAY + 2. * TRANSPORT_GAP + LIKE_GAP;
        assert!(W - 2. * PAD >= buttons + VOLUME + LEVEL_W + 2. * VOLUME_GAP + 16.);
        assert!(H - 24. >= COVER + RAIL_H + PLAY);
        assert_eq!(metadata("海風\r\n  Grüße\t夏".into()), "海風 Grüße 夏");
        assert_eq!(stamp(182., 192.), "03:02");
        assert_eq!(stamp(2., 3600.), "0:00:02");
        assert_eq!(stamp(3661., 7200.), "1:01:01");
        assert!(stamp_width(3600.) > stamp_width(3599.));
        assert!(stamp_width(36000.) > stamp_width(3600.));
    }

    #[test]
    fn transport_motion_settles_reverses_and_obeys_reduced_motion() {
        let at = Instant::now();
        let mut m = Motion::default();
        assert!(!m.update(at, true, false, true, false));
        assert_eq!(m.play.value(), 1.);
        assert_eq!(m.song.value(), 1.);
        assert!(m.update(at, false, true, true, false));
        assert!(m.update(at + Duration::from_millis(25), true, false, false, false));
        for frame in 2..=20 {
            m.update(
                at + Duration::from_millis(25 * frame),
                true,
                false,
                false,
                false,
            );
        }
        assert!(!m.update(at + Duration::from_secs(1), true, false, false, false));
        assert!(!m.update(at + Duration::from_secs(2), false, true, true, true));
        assert_eq!(
            (m.play.value(), m.mute.value(), m.song.value()),
            (0., 1., 1.)
        );
    }
}

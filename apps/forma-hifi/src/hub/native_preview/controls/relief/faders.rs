//! Dispatch actual pointer events to the two dock rails. The fixture is a
//! 48 s silent WAV, paused at 8 s. No captured desktop or system audio.
use super::{AppState, Gesture};

pub(super) fn sequence() -> Vec<(usize, Gesture, &'static str)> {
    use Gesture::*;
    let away = Move(22., 411.);
    vec![
        (28, away, "f00-rest"),
        (21, Move(998., 766.), "f01-volume-hover"),
        (15, Down, "f02-volume-pressed"),
        (46, Glide(931., 740.), "f03-quarter"),
        (39, Glide(974., 766.), "f04-three-quarters"),
        (18, Up, "f05-volume-up"),
        (12, Move(878., 766.), ""),
        (12, Down, "f06-mute-held"),
        (25, Up, "f07-muted"),
        (13, Down, ""),
        (25, Up, "f08-restore"),
        (20, Move(406., 802.), "f09-inspect"),
        (17, Down, "f10-preview"),
        (65, Glide(830., 802.), "f11-scrub"),
        (20, Glide(830., 739.), "f12-fine"),
        (45, Glide(468., 739.), "f13-tenth-speed"),
        (18, Glide(468., 802.), "f14-return"),
        (31, Up, "f15-commit"),
        (16, Move(1197., 766.), ""),
        (14, Down, ""),
        (30, Up, "f16-controls"),
        (14, Move(1060., 177.), ""),
        (15, Down, "f17-mixer"),
        (45, Glide(933., 177.), "f18-mixer-drag"),
        (14, Up, "f19-mixer-up"),
        (13, Move(1197., 766.), ""),
        (10, Down, ""),
        (31, Up, "f20-close"),
        (16, Move(550., 802.), ""),
        (12, Down, ""),
        (39, Glide(1231., 802.), "f21-end"),
        (51, Glide(9., 802.), "f22-start"),
        (34, Glide(582., 802.), ""),
        (17, Up, "f23-drop"),
        (30, away, "f24-settled"),
    ]
}

pub(super) fn validate(label: &str, s: &AppState) {
    if !label.starts_with('f') {
        return;
    }
    let preview = s.full_seek_preview.get();
    let position = s.snap.position;
    let volume = s.snap.volume;
    let check = |test: bool| {
        assert!(
            test,
            "{label}: preview={preview:?} position={position} volume={volume} dragging={} playing={} selected={:?} duration={}",
            s.volume_drag.get(),
            s.snap.playing,
            s.selected,
            s.snap.duration
        )
    };
    check(!s.snap.playing && s.selected == Some(1));
    match label {
        "f00-rest" => check((position - 8.).abs() < 0.1 && preview.is_none()),
        "f02-volume-pressed" => check(s.volume_drag.get() && volume > 0.97),
        "f03-quarter" => check(s.volume_drag.get() && (0.18..0.30).contains(&volume)),
        "f04-three-quarters" => check(s.volume_drag.get() && (0.66..0.80).contains(&volume)),
        "f05-volume-up" | "f08-restore" => {
            check(!s.volume_drag.get() && (0.66..0.80).contains(&volume))
        }
        "f07-muted" => check(volume <= 0.001),
        "f09-inspect" => {
            check(preview.is_none() && (position - 8.).abs() < 0.1);
            check(
                s.seek_ui
                    .inspector
                    .point()
                    .is_some_and(|p| !p.fine && (p.seconds - 14.63).abs() < 0.18),
            );
        }
        "f10-preview" => check(preview.is_some_and(|p| (p - 14.63).abs() < 0.18)),
        "f11-scrub" | "f12-fine" => check(preview.is_some_and(|p| (p - 33.20).abs() < 0.18)),
        "f13-tenth-speed" | "f14-return" => {
            check(preview.is_some_and(|p| (p - 31.61).abs() < 0.18) && (position - 8.).abs() < 0.1);
            check(
                s.seek_ui
                    .inspector
                    .point()
                    .is_some_and(|p| p.fine == (label == "f13-tenth-speed")),
            )
        }
        "f15-commit" => check(preview.is_none() && (position - 31.61).abs() < 0.18),
        "f16-controls" => check(s.immersive.sheet_open && s.immersive.sheet_tab == 2),
        "f17-mixer" => check(s.volume_drag.get() && (0.48..0.86).contains(&volume)),
        "f18-mixer-drag" => check(s.volume_drag.get() && (0.06..0.49).contains(&volume)),
        "f19-mixer-up" => check(!s.volume_drag.get() && (0.06..0.49).contains(&volume)),
        "f20-close" => check(!s.immersive.sheet_open),
        "f21-end" => check(preview == Some(48.)),
        "f22-start" => check(preview == Some(0.)),
        "f23-drop" | "f24-settled" => check(preview.is_none() && (position - 22.34).abs() < 0.18),
        _ => {}
    }
}

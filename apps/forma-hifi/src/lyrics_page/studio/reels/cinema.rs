//! Two first cuts for the projection lab. All times, including the overlap
//! handles on the incoming shot, are relative to the audio sample counter.
use super::LyricStyle;
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::lyrics_page::studio) struct Sample {
    pub shots: [f32; 4],
    pub lens: [f32; 4],
    pub title: [f32; 4],
    pub dark_ink: bool,
}

#[derive(Clone, Copy)]
struct Shot {
    cut: f64,
    handle: f64,
    title: [f32; 4],
    dark_ink: bool,
}
const fn shot(cut: f64, handle: f64, title: [f32; 4], dark_ink: bool) -> Shot {
    Shot {
        cut,
        handle,
        title,
        dark_ink,
    }
}

// Each shot ends on its cut. Its successor starts 'handle' seconds earlier.
// Title coordinates are measured in the available text area, not screen pixels.
const COAST: &[Shot] = &[
    shot(8., 1.40, [0.30, 0.224, 0.405, 0.125], false),
    shot(16., 1.28, [0.251, 0.53, 0.348, 0.128], false),
    shot(24., 1.35, [0.287, 0.37, 0.392, 0.119], false),
    shot(28., 1.45, [0.56, 0.30, 0.354, 0.118], false),
    shot(35.9, 1.02, [0.297, 0.317, 0.357, 0.18], true),
    shot(40., 0., [0.363, 0.324, 0.258, 0.143], true),
];
const ROMA: &[Shot] = &[
    shot(6., 1.1, [0.29, 0.61, 0.429, 0.145], false),
    shot(12., 1.1, [0.647, 0.176, 0.278, 0.136], true),
    shot(18., 1.25, [0.26, 0.43, 0.397, 0.135], false),
    shot(22., 0.70, [0.5, 0.47, 0.183, 0.202], true),
    shot(30., 0., [0.23, 0.667, 0.299, 0.14], false),
];

fn script(style: LyricStyle) -> &'static [Shot] {
    if style == LyricStyle::Roma {
        ROMA
    } else {
        COAST
    }
}

// A shot's lead-in belongs to that shot, including when a different
// preceding shot has been selected for this particular song.
pub(super) fn clip(style: LyricStyle, id: usize) -> (f32, f32, [f32; 4], bool) {
    let film = script(style);
    let shot = film[id];
    let start = if id == 0 {
        0.
    } else {
        film[id - 1].cut - film[id - 1].handle
    };
    (start as f32, shot.cut as f32, shot.title, shot.dark_ink)
}

pub(super) fn handle(style: LyricStyle, id: usize) -> f32 {
    script(style)[id].handle as f32
}

pub(super) fn enabled(style: LyricStyle) -> bool {
    cfg!(all(windows, feature = "cinema-preview"))
        && matches!(style, LyricStyle::Roma | LyricStyle::Coast)
}

pub(super) fn study(style: LyricStyle) -> bool {
    static LAB: OnceLock<bool> = OnceLock::new();
    enabled(style)
        && *LAB.get_or_init(|| {
            if cfg!(test) {
                std::env::var_os("FORMA_PV_CINEMA").is_some()
            } else {
                std::env::args_os().any(|s| s == "--cinema-preview")
                    && std::env::args_os().any(|s| s == "--preview-lyrics")
            }
        })
}

pub(super) fn sample(style: LyricStyle, at: f64, still: bool) -> Option<Sample> {
    study(style).then(|| project(script(style), at, still))
}

fn project(script: &[Shot], at: f64, still: bool) -> Sample {
    let last = script.len() - 1;
    let t = if still || !at.is_finite() {
        0.
    } else {
        at.clamp(0., script[last].cut)
    };
    let current = script.partition_point(|s| s.cut <= t).min(last);
    let next = (current + 1).min(last);
    let a = script[current];
    let phase = |i: usize| {
        let start = if i == 0 {
            0.
        } else {
            script[i - 1].cut - script[i - 1].handle
        };
        ((t - start) / (script[i].cut - start)).clamp(0., 1.) as f32
    };
    let join = if a.handle > 0. {
        ((t - a.cut + a.handle) / a.handle).clamp(0., 1.) as f32
    } else {
        0.
    };
    Sample {
        shots: [current as f32, phase(current), next as f32, phase(next)],
        lens: [join, t as f32, u8::from(still) as f32, t as f32],
        title: a.title,
        dark_ink: a.dark_ink,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlaps_do_not_reset_the_incoming_camera_at_the_cut() {
        for script in [COAST, ROMA] {
            for (i, s) in script.iter().enumerate().take(script.len() - 1) {
                let start = project(script, s.cut - s.handle, false);
                let middle = project(script, s.cut - 0.5 * s.handle, false);
                let left = project(script, s.cut - 0.00001, false);
                let right = project(script, s.cut, false);
                assert_eq!(start.shots[3], 0.);
                assert_eq!(right.shots[0], (i + 1) as f32);
                assert!(middle.shots[3] > 0. && (middle.lens[0] - 0.5).abs() < 1e-5);
                assert!((left.shots[3] - right.shots[1]).abs() < 1e-4);
                assert_eq!(right.lens[0], 0.);
            }
        }
    }

    #[test]
    fn seeking_pausing_and_still_mode_are_absolute() {
        for script in [COAST, ROMA] {
            let frozen = project(script, 0., true);
            let frames: Vec<_> = (0..=1200)
                .map(|i| project(script, i as f64 / 30., false))
                .collect();
            for i in (0..frames.len()).rev() {
                let t = i as f64 / 30.;
                assert_eq!(frames[i], project(script, t, false));
                assert_eq!(frozen, project(script, t, true));
                assert!(frames[i].shots.into_iter().all(f32::is_finite));
            }
            assert_eq!(frames[0], project(script, -1., false));
            assert_eq!(frames[1200], project(script, 1000., false));
        }
    }
}

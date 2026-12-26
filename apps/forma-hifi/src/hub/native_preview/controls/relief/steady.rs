//! Check the original GPU rows during uninterrupted playback, before video
//! compression. The pointer stays in the left gutter for the entire capture.
use super::AppState;
use std::{fs::File, io::Write, path::Path};

pub(super) struct Readback {
    log: File,
    light: bool,
    samples: Vec<[f32; 4]>,
}

impl Readback {
    pub fn new(directory: &Path, light: bool) -> Self {
        let mut log = File::create(directory.join("playback.csv")).unwrap();
        writeln!(
            log,
            "frame,engine_s,display_s,index_px,index_contrast,elapsed_luma,remaining_luma"
        )
        .unwrap();
        Self {
            log,
            light,
            samples: Vec::new(),
        }
    }

    pub fn sample(&mut self, slot: usize, s: &AppState, frame: &image::RgbaImage) {
        // Let the real silent engine start and the play button settle.
        if slot < 36 {
            return;
        }
        assert!(s.snap.playing && !s.over_seek_bar() && s.full_seek_preview.get().is_none());
        let time = s.playhead.value();
        let duration = s.transport_duration() as f32;
        assert!((duration - 48.).abs() < 0.01);
        let scale = frame.width() as f32 / 1240.;
        let x = (72. + 1096. * time / duration) * scale;
        let y = (frame.height() as f32 - 18. * scale).floor() as i32;
        let luma = |x: i32, y: i32| {
            let [r, g, b, _] = frame.get_pixel(x as u32, y as u32).0;
            (54. * r as f32 + 183. * g as f32 + 19. * b as f32) / 256.
        };
        let cy = |column| (luma(column, y - 1) + luma(column, y) + luma(column, y + 1)) / 3.;
        let cx = x.floor() as i32;
        let shoulder = (3.3 * scale).round() as i32;
        let base = (cy(cx - shoulder) + cy(cx + shoulder)) * 0.5;
        let sign = if self.light { -1. } else { 1. };
        // Count ink, not the number of non-empty pixels. A fractional edge
        // can straddle two columns with the same combined optical weight.
        let reach = (1.5 * scale).ceil() as i32;
        let weight = (cx - reach..=cx + reach)
            .map(|i| (sign * (cy(i) - base)).max(0.))
            .sum::<f32>()
            / scale;
        let segment = |logical: f32| {
            let left = (logical * scale) as i32;
            (left..left + 48).map(cy).sum::<f32>() / 48.
        };
        let elapsed = segment(114.);
        let rest = segment(931.);
        writeln!(
            self.log,
            "{slot},{},{time},{x},{weight},{elapsed},{rest}",
            s.snap.position
        )
        .unwrap();
        self.samples.push([time, weight, elapsed, rest]);
    }

    pub fn verify(self) {
        let samples = &self.samples;
        assert!(samples.len() > 180, "insufficient playback frames");
        let end = samples.last().unwrap()[0];
        assert!(end - samples[0][0] > 4., "playback did not advance");
        assert!(
            samples.windows(2).all(|s| s[1][0] >= s[0][0] - 0.001),
            "time moved backwards"
        );
        let distribution = |field: usize| {
            let mut values = samples.iter().map(|v| v[field]).collect::<Vec<_>>();
            values.sort_by(f32::total_cmp);
            [0, 5, 50, 95, 100].map(|p| values[(values.len() - 1) * p / 100])
        };
        let ink = distribution(1);
        let filled = distribution(2);
        let slot = distribution(3);
        println!(
            "steady {} frames, index {ink:?} elapsed {filled:?} remaining {slot:?}",
            samples.len()
        );
        assert!(
            filled[4] - filled[0] < 2. && slot[4] - slot[0] < 2.,
            "track flashed"
        );
        assert!(
            ink[2] > 85. && ink[1] > 0.80 * ink[3],
            "moving index flashed"
        );
    }
}

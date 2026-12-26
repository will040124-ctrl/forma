//! Stroke drawings on a 24-unit grid. Keep transforms inside the button's fixed hit box.
use forma_ui::{ControlPalette, Icon, IconKind, IconSource, ReliefMotion};
use gpui::{
    AnyElement, LineCap, LineJoin, Path, PathBuilder, PathStyle, Pixels, Point, StrokeOptions,
    canvas, point, prelude::*, px,
};

mod relief;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mark {
    Previous,
    Play,
    Next,
    Mute,
    Lyrics,
    Queue,
    Like,
    Download,
    Shuffle,
    Repeat,
    Stage,
    #[cfg(windows)]
    Mini,
    Center,
    Retry,
}

#[derive(Default, Clone, Copy, PartialEq)]
pub(super) struct Pose {
    pub mix: f32,
    pub busy: f32,
    pub volume: f32,
    pub phase: f32,
    pub pulse: f32,
    pub one: bool,
}

fn stroke(weight: f32) -> PathBuilder {
    PathBuilder::default().with_style(PathStyle::Stroke(StrokeOptions {
        line_width: weight,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Default::default()
    }))
}

pub(super) fn glyph(
    mark: Mark,
    palette: ControlPalette,
    pose: Pose,
    motion: Option<ReliefMotion>,
) -> AnyElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let response = motion.as_ref().map(ReliefMotion::pose);
            let shape = Shape::new(mark, pose, response.is_none_or(|r| r.reduced));
            relief::paint(window, bounds.origin, shape, palette, response);
        },
    )
    .size(px(mark.side()))
    .flex_none()
    .into_any_element()
}

impl Mark {
    fn side(self) -> f32 {
        match self {
            Self::Play | Self::Retry => 22.,
            Self::Previous | Self::Next => 23.,
            _ => 20.,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Shape {
    mark: Mark,
    pose: Pose,
}

impl Shape {
    fn new(mark: Mark, mut pose: Pose, reduced: bool) -> Self {
        // The busy wave shares its clock with search. Neither clock should
        // invalidate unrelated keys or a settled play/pause silhouette.
        if mark != Mark::Play {
            pose.busy = 0.;
        }
        if pose.busy == 0. || reduced {
            pose.phase = 0.;
        }
        if reduced || matches!(mark, Mark::Center | Mark::Stage | Mark::Like | Mark::Mute) {
            pose.pulse = 0.;
        }
        Self { mark, pose }
    }

    // Fill + stroke for the static artwork, silhouette + wave while loading.
    fn paths(self, origin: Point<Pixels>) -> [(Option<Path>, f32); 2] {
        use Mark::*;
        let Self { mark, pose } = self;
        let size = mark.side();
        let scale = size / 24.;
        let p = |x: f32, y: f32| origin + point(px(x * scale), px(y * scale));
        let t = pose.mix.clamp(0., 1.);
        let icon = |kind, x, y| {
            Icon::builtin(kind, size, 0)
                .vector_paths(p(x, y))
                .map(|path| (path, 1.))
        };
        let mut path = stroke(scale * 1.9);
        let mut line = |points: &[(f32, f32)]| {
            path.move_to(p(points[0].0, points[0].1));
            for &(x, y) in &points[1..] {
                path.line_to(p(x, y));
            }
        };
        match mark {
            Next => return icon(IconKind::Next, pose.pulse * 1.7, 0.),
            Previous => return icon(IconKind::Prev, -pose.pulse * 1.7, 0.),
            Lyrics => return icon(IconKind::Lyrics, 0., -1.45 * pose.pulse),
            Queue => return icon(IconKind::Queue, 0., -1.45 * pose.pulse),
            Download => return icon(IconKind::Download, 0., 1.45 * pose.pulse),
            #[cfg(windows)]
            Mini => return icon(IconKind::MiniPlayer, 1.15 * pose.pulse, 1.15 * pose.pulse),
            Play => {
                let busy = pose.busy.clamp(0., 1.);
                // Enter from the current play/pause shape. During a stall
                // the two pause strokes bend into the two halves of one wave.
                let blend = busy + (1. - busy) * t * (busy * 7.).min(1.);
                let mut fill = None;
                if blend < 1. {
                    let inset = 0.8 * pose.pulse + 1.6 * busy;
                    let glyph = Icon::new(IconSource::PlayPause(t), size - inset * 2., 0);
                    let [body, _] = glyph.vector_paths(origin + point(px(inset), px(inset)));
                    fill = body;
                }
                let mut stroke_path = None;
                if busy > 0. {
                    let bars = t * (1. - busy);
                    let mut wave = stroke(scale * (2.1 + 2.6 * bars));
                    for side in [0., 1.] {
                        for i in 0..=24 {
                            let v = i as f32 / 24.;
                            let u = (side + v) * 0.5;
                            let a = u * std::f32::consts::PI;
                            let y = (a * 2.8 - pose.phase * 1.72).sin() * a.sin().powi(2) * 7.;
                            let at = p(
                                (2. + 20. * u) * (1. - bars) + (7.45 + 9.1 * side) * bars,
                                12. + y * (1. - bars) + (6.5 - 13. * v) * bars,
                            );
                            if i == 0 {
                                wave.move_to(at);
                            } else {
                                wave.line_to(at);
                            }
                        }
                    }
                    stroke_path = wave.build().ok();
                }
                return [(fill, 1. - blend), (stroke_path, blend)];
            }
            Mute => {
                return Icon::new(
                    IconSource::Volume {
                        level: pose.volume,
                        mute: t,
                    },
                    size,
                    0,
                )
                .vector_paths(origin)
                .map(|path| (path, 1.));
            }
            Like | Repeat | Shuffle | Stage | Center => {
                let (kind, amount) = match mark {
                    Like => (IconKind::Heart, t),
                    Repeat if pose.one => (IconKind::RepeatOne, pose.pulse),
                    Repeat => (IconKind::Repeat, pose.pulse),
                    Shuffle => (IconKind::Shuffle, pose.pulse),
                    Stage => (IconKind::Expand, t),
                    Center => (IconKind::Sliders, 0.),
                    _ => unreachable!(),
                };
                return Icon::builtin(kind, size, 0)
                    .vector_paths_at(origin, amount)
                    .map(|path| (path, 1.));
            }
            Retry => {
                line(&[(15., 9.), (20., 9.), (20., 4.)]);
                path.move_to(p(20., 9.));
                path.cubic_bezier_to(p(4., 12.), p(17., 1.), p(4., 3.));
                path.cubic_bezier_to(p(19., 16.), p(4., 20.), p(14., 24.));
            }
        }
        [(None, 1.), (path.build().ok(), 1.)]
    }
}

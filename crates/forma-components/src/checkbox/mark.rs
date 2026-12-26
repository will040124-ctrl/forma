//! A single relief sample belongs to the entire row. Only the little key
//! catches the broad light; the rest of the row has no painted background.
use crate::{ReliefMotion, relief::Cap};
use forma_material::Porcelain;
use forma_theme::ControlPalette;
use gpui::{
    Canvas, LineCap, LineJoin, PathBuilder, PathStyle, StrokeOptions, canvas, point, prelude::*, px,
};

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Mark {
    Square,
    Round,
    Tick,
}

impl Mark {
    pub(crate) fn element(
        self,
        palette: ControlPalette,
        motion: ReliefMotion,
        selected: bool,
        enabled: bool,
    ) -> Canvas<()> {
        let size = match self {
            Self::Square => 20.,
            Self::Round => 18.,
            Self::Tick => 16.,
        };
        canvas(
            |_, _, _| (),
            move |bounds, _, w, _| {
                let pose = motion.pose();
                if self != Self::Tick {
                    let mut cap = Cap::neutral(palette);
                    cap.pressure = if enabled {
                        pose.depth
                    } else if selected {
                        Porcelain::LATCH
                    } else {
                        0.
                    };
                    cap.hover = pose.hover;
                    cap.paint(bounds, if self == Self::Square { 5. } else { 99. }, w);
                }
                // Pressing alone never creates a tick. When a selection is
                // retargeted its previous mark cannot overlap the new one.
                if !selected {
                    return;
                }
                let amount = if enabled { pose.selection } else { 1. };
                if amount < 0.002 {
                    return;
                }
                let centre = bounds.center();
                let side = f32::from(bounds.size.width.min(bounds.size.height));
                if side <= 0. {
                    return;
                }
                let travel = if pose.reduced {
                    0.
                } else if self == Self::Tick {
                    pose.offset_y()
                } else {
                    0.29 * pose.depth + 0.36 * pose.press
                };
                let at = |x: f32, y: f32| centre + point(px(x * side), px(y * side + travel));
                let mut cut = PathBuilder::default().with_style(PathStyle::Stroke(StrokeOptions {
                    line_width: if self == Self::Square {
                        (1.95 * side / size).clamp(1.4, 2.4)
                    } else {
                        1.65
                    },
                    line_cap: LineCap::Round,
                    line_join: LineJoin::Round,
                    ..Default::default()
                }));
                cut.move_to(at(-0.246, 0.));
                cut.line_to(at(-0.077, 0.163));
                cut.line_to(at(0.247, -0.181));
                motion.paint_paths(w, &[cut.build().ok()], palette.text, amount, palette);
            },
        )
        .size(px(size))
        .flex_none()
    }
}

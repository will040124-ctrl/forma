use crate::IconSource;
use forma_theme::ControlPalette;
use gpui::{BoxShadow, ElementId, SpringPlayback, px, rgba};

/// Stable child id derived from a component id. GPUI keeps animation state by
/// element id, so decorative children must not collide across instances.
pub(crate) fn sub_id(id: &ElementId, suffix: &str) -> ElementId {
    ElementId::Name(format!("{id:?}:{suffix}").into())
}

pub(crate) fn cap_shadow(palette: ControlPalette) -> Vec<BoxShadow> {
    vec![
        BoxShadow::new(px(0.0), px(1.0), rgba(palette.elevation().shadow).into())
            .blur_radius(px(4.0)),
    ]
}

pub(crate) fn spring_playback(reduced: bool) -> SpringPlayback {
    if reduced {
        SpringPlayback::Completed
    } else {
        SpringPlayback::Running
    }
}

pub(crate) fn chevron(turns: i32) -> IconSource {
    let points = [
        [0.32, 0.19],
        [0.68, 0.50],
        [0.32, 0.81],
        [0.25, 0.73],
        [0.52, 0.50],
        [0.25, 0.27],
    ];
    IconSource::polygons(vec![
        points
            .into_iter()
            .map(|mut point| {
                for _ in 0..turns.rem_euclid(4) {
                    point = [1.0 - point[1], point[0]];
                }
                point
            })
            .collect(),
    ])
}

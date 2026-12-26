use crate::{IconKind, IconSource};
use forma_theme::ControlPalette;
use gpui::{Background, BoxShadow, ElementId, Rgba, SpringPlayback, linear_color_stop, linear_gradient, px, rgba};

/// Stable child id derived from a component id. GPUI keeps animation state by
/// element id, so decorative children must not collide across instances.
pub(crate) fn sub_id(id: &ElementId, suffix: &str) -> ElementId {
    ElementId::Name(format!("{id:?}:{suffix}").into())
}

/// Two-layer physical elevation shadow: crisp near-contact shadow + soft ambient falloff.
pub(crate) fn cap_shadow(palette: ControlPalette) -> Vec<BoxShadow> {
    let base = palette.elevation().shadow;
    let rgb_part = base & 0xffff_ff00;
    let alpha = base & 0xff;
    let contact = rgb_part | ((alpha as f32 * 0.72).round() as u32).min(0xff);
    let ambient = rgb_part | ((alpha as f32 * 0.42).round() as u32).min(0xff);
    vec![
        BoxShadow::new(px(0.0), px(1.0), rgba(contact).into()).blur_radius(px(2.0)),
        BoxShadow::new(px(0.0), px(2.8), rgba(ambient).into()).blur_radius(px(6.5)),
    ]
}

/// The same top light falls across buttons and the caps on switches and sliders.
pub(crate) fn cap_finish(base: Rgba, pressure: f32) -> Background {
    let pressure = pressure.clamp(0.0, 1.0);
    linear_gradient(
        180.0,
        linear_color_stop(shade(base, 0.13 - 0.18 * pressure), 0.0),
        linear_color_stop(shade(base, -0.085 + 0.115 * pressure), 1.0),
    )
}

pub(crate) fn well_finish(base: Rgba, vertical: bool) -> Background {
    linear_gradient(
        if vertical { 90.0 } else { 180.0 },
        linear_color_stop(shade(base, -0.36), 0.0),
        linear_color_stop(shade(base, 0.06), 1.0),
    )
}

fn shade(color: Rgba, amount: f32) -> Rgba {
    let endpoint = if amount < 0.0 { 0.0 } else { 1.0 };
    let weight = amount.abs();
    let channel = |value| value + (endpoint - value) * weight;
    Rgba { r: channel(color.r), g: channel(color.g), b: channel(color.b), ..color }
}

/// Match the app's navigation response. Keep GPUI's velocity-preserving
/// retargeting, with no oscillation at either end of a track.
pub(crate) fn selection_spring() -> gpui::SpringConfig {
    let spring = forma_motion::MotionPreset::Precision.spring_from(0.).with_critical_damping();
    gpui::SpringConfig::new(spring.stiffness, spring.damping, spring.mass)
}

pub(crate) fn spring_playback(reduced: bool) -> SpringPlayback {
    if reduced {
        SpringPlayback::Completed
    } else {
        SpringPlayback::Running
    }
}

#[cfg(test)]
mod motion_tests {
    use super::*;

    #[test]
    fn selection_motion_can_reverse_without_bounce_or_frame_rate_drift() {
        let config = selection_spring();
        assert!((config.canonical().1 - 1.).abs() < 1e-5);
        let mut reference = gpui::SpringState::default();
        for target in [1., 0., 1., 0.] {
            let start = reference;
            reference = config.step(start, target, 1. / 12.);
            for fps in [60, 120, 144] {
                let mut state = start;
                for _ in 0..fps / 12 {
                    state = config.step(state, target, 1. / fps as f32);
                    assert!((0.0..=1.0).contains(&state.position));
                }
                assert!((reference.position - state.position).abs() < 1e-5);
                assert!((reference.velocity - state.velocity).abs() < 1e-4);
            }
        }
        assert!(matches!(spring_playback(true), SpringPlayback::Completed));
        assert!(matches!(spring_playback(false), SpringPlayback::Running));
    }
}

pub(crate) fn chevron(turns: i32) -> IconSource {
    let kind = match turns.rem_euclid(4) {
        0 => IconKind::ChevronRight,
        1 => IconKind::ChevronDown,
        2 => IconKind::ChevronLeft,
        _ => IconKind::ChevronUp,
    };
    IconSource::Builtin(kind)
}

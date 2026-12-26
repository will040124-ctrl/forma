//! Shared transitions for the playback card and the immersive player.
use std::sync::Arc;

use forma_ui::{CONTINUOUS_RECT_SMOOTHNESS, MotionPreset, MotionValue};
use gpui::{BoxShadow, Div, RenderImage, canvas, div, prelude::*, px};

use crate::{
    hub::{Sleeve, cover_corner_radius},
    state::AppState,
};

type Art = Arc<RenderImage>;

pub(crate) struct PlaybackMotion {
    pub button: MotionValue,
    pub acoustic: MotionValue,
    metadata: MotionValue,
    artwork: MotionValue,
    photo: MotionValue,
    developing: Option<Sleeve>,
    song: u64,
    requested: Option<(u64, f32)>,
    direction: f32,
    artwork_direction: f32,
    current: Option<Art>,
    outgoing: Option<Art>,
    print: Option<Sleeve>,
    previous_print: Option<Sleeve>,
}

impl Default for PlaybackMotion {
    fn default() -> Self {
        let spring = |initial, preset| MotionValue::new(initial, preset).with_critical_damping();
        Self {
            button: spring(0.0, MotionPreset::Precision),
            acoustic: crate::hub::navigation::transition(0.0),
            metadata: spring(1.0, MotionPreset::Focus),
            artwork: spring(1.0, MotionPreset::Natural),
            photo: spring(1., MotionPreset::Precision),
            developing: None,
            song: 0,
            requested: None,
            direction: 1.0,
            artwork_direction: 0.0,
            current: None,
            outgoing: None,
            print: None,
            previous_print: None,
        }
    }
}

impl PlaybackMotion {
    pub fn stepped(&mut self, song: u64, delta: i64) {
        self.requested = Some((song, delta.signum() as f32));
    }

    pub fn update(
        &mut self,
        song: u64,
        cover: Option<Art>,
        print: Option<Sleeve>,
        playing: bool,
        acoustic: bool,
        reduced: bool,
        dt: f32,
    ) -> bool {
        let changed = self.song != song;
        let request = self.requested.take();
        if changed {
            self.direction = request
                .filter(|(key, _)| *key == song)
                .map_or(1.0, |(_, dir)| dir);
            self.song = song;
            self.metadata.jump_to(0.0);
        }
        let new_art = match (&self.current, &cover) {
            (Some(a), Some(b)) => !Arc::ptr_eq(a, b),
            (None, None) => print != self.print,
            _ => true,
        };
        let developed = !changed && self.current.is_none() && self.print.is_some()
            && cover.is_some() && print.is_none();
        if developed {
            // The bitmap can arrive halfway through a horizontal skip. Give
            // it a separate opacity clock; do not reset the sleeve's position.
            self.developing = self.print.take();
            self.photo.jump_to(0.);
            self.current = cover;
        } else if new_art {
            self.developing = None;
            self.photo.jump_to(1.);
            let reversing = changed
                && !self.artwork.is_settled()
                && (self
                    .outgoing
                    .as_ref()
                    .zip(cover.as_ref())
                    .is_some_and(|(a, b)| Arc::ptr_eq(a, b))
                    || (print.is_some() && print == self.previous_print));
            if reversing {
                // Same two sleeves, opposite direction. Complementing the progress
                // preserves both positions even if the user reverses mid-frame.
                self.outgoing = self.current.take();
                self.previous_print = self.print.take();
                self.artwork.complement();
                self.artwork_direction = -self.artwork_direction;
            } else if changed || self.artwork.is_settled() || self.current.is_some() {
                // If a third song arrives early, keep the dominant sleeve moving.
                // Late image decodes replace the incoming placeholder in place.
                if self.artwork.value() >= 0.5
                    || (self.outgoing.is_none() && self.previous_print.is_none())
                {
                    self.outgoing = self.current.take();
                    self.previous_print = self.print.take();
                    self.artwork.jump_to(0.0);
                    self.artwork_direction =
                        if changed && (self.outgoing.is_some() || self.previous_print.is_some()) {
                            self.direction
                        } else {
                            0.0
                        };
                }
            }
            self.current = cover;
            self.print = print;
        }

        let mut moving = false;
        for (spring, target) in [
            (&mut self.button, if playing { 1.0 } else { 0.0 }),
            (&mut self.acoustic, if acoustic { 1.0 } else { 0.0 }),
            (&mut self.metadata, 1.0),
            (&mut self.artwork, 1.0),
            (&mut self.photo, 1.0),
        ] {
            spring.set_reduced(reduced);
            spring.retarget(target);
            moving |= spring.step(dt);
        }
        if self.photo.is_settled() || changed {
            self.developing = None;
        }
        if self.artwork.is_settled() {
            self.outgoing = None;
            self.previous_print = None;
        }
        moving
    }

    pub fn label(&self, line: Div, secondary: bool) -> Div {
        let delay = if secondary { 0.16 } else { 0.0 };
        let t = ((self.metadata.value() - delay) / (1.0 - delay)).clamp(0.0, 1.0);
        line.relative()
            .left(px(self.direction * (1.0 - t) * 12.0))
            .opacity(t)
    }
}

impl AppState {
    pub(crate) fn moving_artwork(&self, slot: f32, side: f32, shadow: Vec<BoxShadow>) -> Div {
        let m = &self.play_motion;
        let t = m.artwork.value().clamp(0.0, 1.0);
        // Adjacent sleeves stay separated by a narrow gutter. Only the
        // outer edges fade; the two photographs never dissolve into each other.
        let travel = side * 1.015 * m.artwork_direction;
        let alpha = |progress: f32| {
            if travel == 0.0 {
                return progress;
            }
            let u = (progress / 0.47).clamp(0.0, 1.0);
            u * u * (3.0 - 2.0 * u)
        };
        let palette = self.palette();
        let layer = |art: Option<Art>,
                     print: Option<Sleeve>,
                     size: f32,
                     dx: f32,
                     opacity: f32,
                     shadows: Vec<BoxShadow>| {
            let radius = cover_corner_radius(size);
            let inset = (slot - size) * 0.5;
            div()
                .absolute()
                .left(px(inset + dx))
                .top(px(inset))
                .size(px(size))
                .opacity(opacity)
                .when(!shadows.is_empty(), |d| {
                    d.child(
                        canvas(
                            |_, _, _| (),
                            move |bounds, _, window, _| {
                                forma_ui::paint_squircle_shadow(
                                    window,
                                    bounds,
                                    radius,
                                    CONTINUOUS_RECT_SMOOTHNESS,
                                    &shadows,
                                );
                            },
                        )
                        .absolute()
                        .inset_0(),
                    )
                })
                .child(if let Some(glass) = print {
                    Self::glass_cover(glass, size)
                } else {
                    Self::cover_finish(art, size, radius, palette)
                })
        };
        let incoming_size = side * (0.93 + 0.07 * t);
        let incoming_x = travel * (1. - t);
        div()
            .relative()
            .size(px(slot))
            .flex_none()
            .when(m.outgoing.is_some() || m.previous_print.is_some(), |d| {
                d.child(layer(
                    m.outgoing.clone(),
                    m.previous_print,
                    side * (1.0 - 0.07 * t),
                    -travel * t,
                    alpha(1.0 - t),
                    vec![],
                ))
            })
            .when_some(m.developing, |d, sleeve| {
                d.child(layer(None, Some(sleeve), incoming_size, incoming_x, alpha(t), vec![]))
            })
            .child(layer(
                m.current.clone(),
                m.print,
                incoming_size,
                incoming_x,
                alpha(t) * if m.developing.is_some() { m.photo.value() } else { 1. },
                shadow,
            ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_late_cover_develops_inside_the_moving_slot_and_drops_the_print() {
        let mut m = PlaybackMotion::default();
        let a = Sleeve::new("A","",false);
        let b = Sleeve::new("B","",false);
        let art = crate::visual::rgba_to_render_image(&[22, 32, 42, 255], 1, 1).unwrap();
        m.update(1,None,Some(a),true,false,true,0.);
        m.update(2,None,Some(b),true,false,false,0.06);
        let before = (m.artwork.value(),m.artwork.velocity());
        m.update(2,Some(art.clone()),None,true,false,false,0.);
        assert_eq!(before,(m.artwork.value(),m.artwork.velocity()));
        assert_eq!(m.developing,Some(b));
        assert_eq!(m.photo.value(),0.);
        m.update(2,Some(art.clone()),None,true,false,false,0.04);
        assert!((0.0..1.0).contains(&m.photo.value()));
        m.update(3,None,Some(a),true,false,true,0.);
        assert!(m.developing.is_none() && m.current.is_none() && m.outgoing.is_none());
        assert_eq!(m.photo.value(),1.);
    }

    #[test]
    fn reversing_a_skip_keeps_the_visible_artwork_in_position() {
        let a = crate::visual::rgba_to_render_image(&[10, 20, 30, 255], 1, 1).unwrap();
        let b = crate::visual::rgba_to_render_image(&[40, 50, 60, 255], 1, 1).unwrap();
        let mut m = PlaybackMotion::default();
        m.update(1, Some(a.clone()), None, false, false, true, 0.01);
        for _ in 0..8 {
            m.update(2, Some(b.clone()), None, true, false, false, 0.01);
        }
        let t = m.artwork.value();
        assert!(t > 0.0 && t < 1.0);
        let speed = m.artwork.velocity();
        assert!(speed > 0.);
        m.stepped(1, -1);
        m.update(1, Some(a.clone()), None, true, false, false, 0.0);
        assert!(Arc::ptr_eq(m.outgoing.as_ref().unwrap(), &b));
        assert!(Arc::ptr_eq(m.current.as_ref().unwrap(), &a));
        assert_eq!(m.artwork_direction, -1.0);
        assert!((m.artwork.value() - (1.0 - t)).abs() < 0.001);
        assert_eq!(m.artwork.velocity(), -speed);
        m.update(1, Some(a), None, false, false, true, 0.01);
        assert!(m.outgoing.is_none());
    }

    #[test]
    fn printed_sleeves_reverse_without_resetting_the_slide() {
        let mut m = PlaybackMotion::default();
        m.update(
            1,
            None,
            Some(Sleeve::new("风铃", "", false)),
            true,
            false,
            true,
            0.01,
        );
        m.update(
            2,
            None,
            Some(Sleeve::new("Garden", "", false)),
            true,
            false,
            false,
            0.05,
        );
        let t = m.artwork.value();
        assert_eq!(m.previous_print, Some(Sleeve::new("风铃", "", false)));
        m.stepped(1, -1);
        m.update(
            1,
            None,
            Some(Sleeve::new("风铃", "", false)),
            true,
            false,
            false,
            0.,
        );
        assert_eq!(m.previous_print, Some(Sleeve::new("Garden", "", false)));
        assert_eq!(m.print, Some(Sleeve::new("风铃", "", false)));
        assert!((m.artwork.value() - (1. - t)).abs() < 0.001);
    }
    #[test]
    fn reverse_and_interrupt_without_queuing_or_leaking_direction() {
        let mut m = PlaybackMotion::default();
        let dt = 1.0 / 120.0;
        for _ in 0..8 {
            m.update(2, None, None, true, true, false, dt);
        }
        let before = m.acoustic.value();
        let velocity = m.acoustic.velocity();
        assert!(before > 0.0 && before < 1.0);
        m.stepped(1, -1);
        m.update(1, None, None, false, false, false, 0.);
        assert_eq!(m.acoustic.value(), before);
        assert_eq!(m.acoustic.velocity(), velocity);
        for _ in 0..9 {
            m.update(1, None, None, false, false, false, dt);
        }
        assert!(m.acoustic.value() < before && m.acoustic.velocity() < 0.);
        assert_eq!(m.direction, -1.0);
        m.update(3, None, None, true, false, true, dt);
        assert_eq!(m.direction, 1.0);
        assert_eq!(m.button.value(), 1.0);
        assert_eq!(m.metadata.value(), 1.0);
        assert_eq!(m.acoustic.value(), 0.0);
        assert!(!m.update(3, None, None, true, false, false, dt));
    }
}

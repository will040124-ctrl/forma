use std::rc::Rc;

use accesskit::ActionData;
use gpui::{AccessibleAction as Action, App, Div, Stateful, StatefulInteractiveElement, Window};

use super::Domain;

/// Accessibility input for a numeric control. The range reported by the
/// element and the callback used for pointer input must use these same units.
#[derive(Clone, Copy)]
pub struct RangeActions {
    domain: Domain,
    discrete: bool,
}

impl RangeActions {
    /// Set values on the scale's detents. A zero step permits smooth travel.
    pub fn stepped(min: f32, max: f32, step: f32) -> Self {
        if step > 0. && step.is_finite() {
            Self {
                domain: Domain::new(min, max, step),
                discrete: true,
            }
        } else {
            Self::continuous(min, max, (max - min) / 100.)
        }
    }

    /// Increment relative to the current value, while preserving fractional
    /// positions on an absolute seek (for example 9.25 seconds).
    pub fn continuous(min: f32, max: f32, increment: f32) -> Self {
        Self {
            domain: Domain::new(min, max, increment),
            discrete: false,
        }
    }

    pub(crate) fn increment(self) -> f32 {
        self.domain.step
    }

    fn resolve(self, value: f32, action: Action, data: Option<&ActionData>) -> Option<f32> {
        let d = self.domain;
        if !value.is_finite() || d.max <= d.min {
            return None;
        }
        let next = match action {
            Action::SetValue => {
                let raw = match data? {
                    ActionData::NumericValue(n) => *n,
                    ActionData::Value(text) => text.trim().parse::<f64>().ok()?,
                    _ => return None,
                };
                if !raw.is_finite() {
                    return None;
                }
                let bounded = raw.clamp(d.min as f64, d.max as f64) as f32;
                if self.discrete {
                    d.snap(bounded)
                } else {
                    bounded
                }
            }
            Action::Increment | Action::Decrement => {
                let sign = if action == Action::Increment { 1. } else { -1. };
                if self.discrete {
                    d.next(value, sign)
                } else {
                    d.limit(value + sign * d.step)
                }
            }
            _ => return None,
        };
        (next != value).then_some(next)
    }

    /// Register only for enabled controls. UI Automation sends SetValue even
    /// when assistive tools present a pair of increment/decrement buttons.
    pub fn bind(
        self,
        mut element: Stateful<Div>,
        value: f32,
        emit: impl Fn(&f32, &mut Window, &mut App) + 'static,
    ) -> Stateful<Div> {
        if self.domain.max <= self.domain.min {
            return element;
        }
        let emit = Rc::new(emit);
        for action in [Action::SetValue, Action::Increment, Action::Decrement] {
            let change = emit.clone();
            element = element.on_a11y_action(action, move |data, w, cx| {
                if let Some(next) = self.resolve(value, action, data) {
                    change(&next, w, cx);
                }
            });
        }
        element
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Action::{Decrement, Increment, SetValue};
    use ActionData::{NumericValue, Value};

    #[test]
    fn set_volume_and_eq_follow_control_detents() {
        let v = RangeActions::stepped(0., 1., 0.01);
        let actual = v.resolve(1., SetValue, Some(&NumericValue(0.614))).unwrap();
        assert!((actual - 0.61).abs() < 1e-6);
        assert_eq!(v.resolve(1., Increment, None), None);
        assert_eq!(v.resolve(0.5, SetValue, Some(&NumericValue(3.))), Some(1.));
        let eq = RangeActions::stepped(-12., 12., 0.5);
        assert_eq!(
            eq.resolve(2., SetValue, Some(&Value(" -2.6 ".into()))),
            Some(-2.5)
        );
        assert_eq!(eq.resolve(-11.5, Decrement, None), Some(-12.));
    }

    #[test]
    fn seeks_keep_fractional_seconds_and_end_stop() {
        let wire = RangeActions::continuous(0., 48.5, 1.);
        assert_eq!(
            wire.resolve(8., SetValue, Some(&NumericValue(14.25))),
            Some(14.25)
        );
        assert_eq!(wire.resolve(8.25, Increment, None), Some(9.25));
        assert_eq!(wire.resolve(48., Increment, None), Some(48.5));
        assert_eq!(wire.resolve(0., Decrement, None), None);
        let smooth = RangeActions::stepped(-10., 10., 0.);
        assert_eq!(smooth.resolve(0., Increment, None), Some(0.2));
    }

    #[test]
    fn malformed_or_inactive_requests_do_not_seek() {
        let wire = RangeActions::continuous(0., 48., 1.);
        for payload in [
            None,
            Some(Value("".into())),
            Some(Value("14s".into())),
            Some(NumericValue(f64::NAN)),
            Some(NumericValue(f64::INFINITY)),
        ] {
            assert_eq!(wire.resolve(3., SetValue, payload.as_ref()), None);
        }
        assert_eq!(
            RangeActions::continuous(0., 0., 1.).resolve(0., Increment, None),
            None
        );
    }
}

use std::{marker::PhantomData, rc::Rc};

use forma_material::{Porcelain, PorcelainShape};
use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{
    Bounds, ClickEvent, Context, Div, ElementId, FocusHandle, Pixels, Role, Size, Stateful,
    Toggled, Window, canvas, div, point, prelude::*, px, rgb, rgba, size,
};

use crate::{
    feedback::{Response, interaction},
    relief::{Cap, blend, well},
};

fn switch_track(large: bool) -> Size<Pixels> {
    if large {
        size(px(72.), px(32.))
    } else {
        size(px(52.), px(24.))
    }
}

fn switch_geometry(
    bounds: Bounds<Pixels>,
    size_track: Size<Pixels>,
    t: f32,
    pressure: f32,
) -> (Bounds<Pixels>, Bounds<Pixels>) {
    let track = Bounds::new(
        bounds.center() - point(size_track.width / 2., size_track.height / 2.),
        size_track,
    );
    // A rigid cap is lowered slightly into the well, without stretching.
    let diameter = size_track.height - px(4.);
    let travel = (size_track.width - size_track.height) * t.clamp(0., 1.);
    let depth = px(0.58 * pressure.clamp(0., 1.));
    let origin = track.origin + point(px(2.) + travel, px(2.) + depth);
    (track, Bounds::new(origin, size(diameter, diameter)))
}

/// The track, thumb and contact shadow share one interruptible response.
/// A change of state never alters the row height or the hit target.
pub struct Toggle<V> {
    id: ElementId,
    checked: bool,
    enabled: bool,
    error: bool,
    label: String,
    large: bool,
    reduced_motion: bool,
    focus: FocusHandle,
    on_toggle: Option<Rc<dyn Fn(&mut V, bool, &mut Window, &mut Context<V>)>>,
    _view: PhantomData<fn(&mut V)>,
}

impl<V: 'static> Toggle<V> {
    pub fn new(id: ElementId, checked: bool, focus: &FocusHandle) -> Self {
        Self {
            id,
            checked,
            enabled: true,
            error: false,
            label: crate::control_text("开关", "Toggle").into(),
            large: false,
            reduced_motion: false,
            focus: focus.clone(),
            on_toggle: None,
            _view: PhantomData,
        }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.enabled = !disabled;
        self
    }

    pub fn error(mut self, error: bool) -> Self {
        self.error = error;
        self
    }

    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }

    /// Enlarge the visible track to 72 × 32 and the hit target to 74 × 38.
    pub fn large(mut self, large: bool) -> Self {
        self.large = large;
        self
    }

    pub fn reduced_motion(mut self, reduced: bool) -> Self {
        self.reduced_motion = reduced;
        self
    }

    pub fn on_toggle(
        mut self,
        handler: impl Fn(&mut V, bool, &mut Window, &mut Context<V>) + 'static,
    ) -> Self {
        self.on_toggle = Some(Rc::new(handler));
        self
    }

    pub fn into_element(
        self,
        palette: ControlPalette,
        metrics: ControlMetrics,
        cx: &mut Context<V>,
    ) -> Stateful<Div> {
        let id = self.id;
        let checked = self.checked;
        let enabled = self.enabled;
        let on_toggle = self.on_toggle;
        let size_track = switch_track(self.large);
        let hit_height = size_track.height + px(6.);
        let paint = move |b, state: Response, w: &mut Window| {
            let t = state.selection;
            let pressure = if state.reduced { 0. } else { state.press };
            let (track, thumb) = switch_geometry(b, size_track, t, pressure);
            let dark = palette.is_dark();
            let state_glaze = Porcelain::new(
                PorcelainShape::Switch { position: t },
                pressure,
                state.hover,
                1.,
            );
            if forma_gpui::paint_porcelain(w, track, !dark, state_glaze) {
                return;
            }
            let (off, on) = if dark {
                (rgb(0x171819), rgb(0x4d4944))
            } else {
                (rgb(0xe4e0db), rgb(0xbcb6ad))
            };
            let floor = blend(off, on, t);
            well(
                track,
                f32::from(size_track.height) * 0.5,
                dark,
                floor,
                0.245,
                w,
            );
            let base = if dark {
                blend(rgb(0x938c81), rgb(0xe4dfd6), t)
            } else {
                rgb(0xf0eee9)
            };
            w.with_unsnapped_paint(|w| {
                Cap {
                    base,
                    hover: state.hover,
                    pressure: pressure * 0.69,
                    opacity: 1.,
                }
                .thumb(thumb, w)
            });
        };
        let mut root = div()
            .id(id)
            .relative()
            .w(size_track.width + px(2.))
            .h(hit_height)
            .flex_none()
            .rounded(px(metrics.control_radius.max(f32::from(hit_height) * 0.5)))
            .role(Role::Switch)
            .aria_label(self.label)
            .aria_toggled(if checked {
                Toggled::True
            } else {
                Toggled::False
            })
            .aria_description(if self.error {
                crate::control_text("输入有误", "Invalid input")
            } else {
                ""
            })
            .border_1()
            .border_color(if self.error {
                rgb(palette.error)
            } else {
                rgba(0)
            });

        if enabled {
            let focus = self.focus.clone();
            root = root
                .child(interaction(checked, self.reduced_motion, paint))
                .block_mouse_except_scroll()
                .cursor_pointer()
                .focus_visible(move |style| style.border_color(rgb(palette.focus_ring)))
                .tab_index(0)
                .track_focus(&focus.clone().tab_stop(true))
                .on_click(cx.listener(
                    move |view: &mut V,
                          _: &ClickEvent,
                          window: &mut Window,
                          cx: &mut Context<V>| {
                        if let Some(handler) = on_toggle.as_ref() {
                            handler(view, !checked, window, cx);
                        }
                    },
                ))
        } else {
            root = root.opacity(0.45).child(
                canvas(
                    |_, _, _| {},
                    move |b, _, w, _| {
                        paint(
                            b,
                            Response {
                                selection: if checked { 1. } else { 0. },
                                ..Response::default()
                            },
                            w,
                        )
                    },
                )
                .absolute()
                .inset_0(),
            );
        }

        root
    }
}

pub type PillSwitch<V> = Toggle<V>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rigid_switch_thumb_keeps_both_end_stops_and_clearance() {
        assert_eq!(switch_track(false), size(px(52.), px(24.)));
        assert_eq!(switch_track(true), size(px(72.), px(32.)));
        for large in [false, true] {
            check_thumb(switch_track(large));
        }
    }

    fn check_thumb(track_size: Size<Pixels>) {
        let b = Bounds::new(point(px(13.), px(20.)), track_size + size(px(2.), px(6.)));
        for down in [0., 0.45, 1.] {
            for t in [0., 0.3, 0.5, 0.9, 1.] {
                let (well, cap) = switch_geometry(b, track_size, t, down);
                assert!(well.is_contained_within(&b));
                assert!(cap.is_contained_within(&well));
                assert!(cap.top() - well.top() >= px(2.));
                assert!(well.bottom() - cap.bottom() >= px(1.4));
                assert_eq!(cap.size.width, cap.size.height);
                if t == 0. {
                    assert_eq!(cap.left() - well.left(), px(2.));
                }
                if t == 1. {
                    assert!((f32::from(well.right() - cap.right()) - 2.).abs() < 0.001);
                }
            }
        }
    }
}

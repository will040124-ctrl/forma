use std::{marker::PhantomData, rc::Rc};

use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{
    AnimationExt, ClickEvent, Context, Div, ElementId, FocusHandle, Role, SpringAnimation,
    SpringConfig, Stateful, Toggled, Window, div, prelude::*, px, rgb, rgba,
};

use crate::support::{cap_finish, cap_shadow, spring_playback, sub_id, well_finish};

/// Two-state switch. The knob position is driven by a real spring so an
/// interrupted toggle keeps its velocity instead of restarting.
pub struct Toggle<V> {
    id: ElementId,
    checked: bool,
    enabled: bool,
    error: bool,
    label: String,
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
            label: "开关".into(),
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
        _metrics: ControlMetrics,
        cx: &mut Context<V>,
    ) -> Stateful<Div> {
        let id = self.id;
        let checked = self.checked;
        let enabled = self.enabled;
        let knob_id = sub_id(&id, "knob");
        let color_id = sub_id(&id, "track-color");
        let group = format!("switch:{id:?}");
        let on_toggle = self.on_toggle.clone();

        let elevation = palette.elevation();
        let hover_bg = if checked {
            rgb(palette.accent_hover)
        } else {
            rgba(elevation.well_hover)
        };

        let target = if checked { 22.0 } else { 0.0 };
        let playback = spring_playback(self.reduced_motion);
        let accent = div()
            .absolute()
            .inset_0()
            .rounded_full()
            .bg(cap_finish(rgb(palette.accent), 1.0))
            .with_spring(
                color_id,
                SpringAnimation::new(SpringConfig::new(420.0, 32.0, 1.0))
                    .to(if checked { 1.0 } else { 0.0 })
                    .playback(playback),
                |this, value| this.opacity(value.clamp(0.0, 1.0)),
            );
        let knob_color = if checked {
            if forma_theme::contrast_ratio(0xffffff, palette.accent) >= 2.6 {
                0xffffff
            } else {
                palette.on_accent
            }
        } else {
            0xffffff
        };
        let knob = div()
            .id("cap")
            .absolute()
            .top(px(3.0))
            .w(px(18.0))
            .h(px(18.0))
            .rounded_full()
            .bg(cap_finish(rgb(knob_color), 0.0))
            .shadow(cap_shadow(palette))
            .group_active(group.clone(), move |style| {
                style.w(px(19.5)).ml(px(-0.75)).top(px(3.5))
                    .bg(cap_finish(rgb(knob_color), 1.0))
            })
            .with_spring(
                knob_id,
                SpringAnimation::new(SpringConfig::new(420.0, 32.0, 1.0))
                    .to(target)
                    .playback(playback)
                    .with_epsilon(0.2),
                |this, left| this.left(px(3.0 + left)),
            );

        let mut track = div()
            .id(id)
            .group(group)
            .relative()
            .w(px(48.0))
            .h(px(26.0))
            .rounded_full()
            .role(Role::Switch)
            .aria_label(self.label)
            .aria_toggled(if checked {
                Toggled::True
            } else {
                Toggled::False
            })
            .aria_description(if self.error { "输入有误" } else { "" })
            .bg(well_finish(rgba(elevation.well_bg), false))
            .border_1()
            .border_color(if self.error {
                rgb(palette.error)
            } else if checked {
                rgba(0x00000000)
            } else {
                rgba(elevation.cap_border)
            });

        if enabled {
            let focus = self.focus.clone();
            track = track
                .hover(move |style| style.bg(well_finish(hover_bg, false)))
                .cursor_pointer()
                .focus_visible(move |style| style.border_color(rgb(palette.focus_ring)))
                .tab_index(0)
                .track_focus(&focus)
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
            track = track.opacity(0.45);
        }

        track.child(accent).child(knob)
    }
}

pub type PillSwitch<V> = Toggle<V>;

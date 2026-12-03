use std::{marker::PhantomData, rc::Rc};

use gpui::{Role, Toggled, 
    AnimationExt, ClickEvent, Context, Div, ElementId, FocusHandle, SpringAnimation, SpringConfig,
    Stateful, Window, div, prelude::*, px, rgb, rgba,
};
use forma_theme::{ControlMetrics, ControlPalette};

use crate::support::sub_id;

/// Two-state switch. The knob position is driven by a real spring so an
/// interrupted toggle keeps its velocity instead of restarting.
pub struct Toggle<V> {
    id: ElementId,
    checked: bool,
    enabled: bool,
    error: bool,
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
        let on_toggle = self.on_toggle.clone();

        let track_bg = if checked {
            palette.accent
        } else {
            palette.surface_pressed
        };
        let hover_bg = if checked {
            palette.accent_hover
        } else {
            palette.surface_hover
        };
        let knob_bg = if checked {
            palette.on_accent
        } else {
            palette.text_muted
        };

        let target = if checked { 22.0 } else { 0.0 };
        let knob = div()
            .absolute()
            .top(px(3.0))
            .w(px(18.0))
            .h(px(18.0))
            .rounded_full()
            .bg(rgb(knob_bg))
            .with_spring(
                knob_id,
                SpringAnimation::new(SpringConfig::new(420.0, 32.0, 1.0))
                    .to(target)
                    .with_epsilon(0.2),
                |this, left| this.left(px(3.0 + left)),
            );

        let mut track = div()
            .id(id)
            .relative()
            .w(px(48.0))
            .h(px(26.0))
            .rounded_full()
            .role(Role::Switch)
            .aria_label("开关")
            .aria_toggled(if checked { Toggled::True } else { Toggled::False })
            .aria_description(if self.error { "输入有误" } else { "" })
            .bg(rgb(track_bg))
            .border_1()
            .border_color(if self.error {
                rgb(palette.error)
            } else {
                rgba(0x00000000)
            });

        if enabled {
            let focus = self.focus.clone();
            track = track
                .hover(move |style| style.bg(rgb(hover_bg)))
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

        track.child(knob)
    }
}
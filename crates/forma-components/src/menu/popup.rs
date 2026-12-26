//! Menus and drop-downs share the glass and the printed legends. The glass
//! responds to the whole panel. There are no individual row backgrounds.
use super::MenuItem;
use crate::{
    ControlFeedback, GlassSheet, ReliefKind, ReliefMotion,
    checkbox::Mark,
    material_state::{MaterialState, MaterialSurfaceState},
};
use forma_material::{GlassTier, MaterialSpec};
use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{
    App, Div, ElementId, FocusHandle, MouseButton, Role, Stateful, div, prelude::*, px, rgb,
};

#[derive(Clone, Copy)]
pub(crate) struct Popup {
    pub palette: ControlPalette,
    pub metrics: ControlMetrics,
    pub reduced: bool,
}

impl Popup {
    pub fn surface(
        self,
        panel: Stateful<Div>,
        id: ElementId,
        focus: &FocusHandle,
        material: Option<MaterialState>,
        enabled: bool,
    ) -> Stateful<Div> {
        let radius = self.metrics.control_radius;
        let Some(material) = material else {
            return panel.child(
                GlassSheet::new(id, GlassTier::Popover)
                    .radius(radius)
                    .reduced_motion(self.reduced)
                    .background(self.palette),
            );
        };
        let panel = panel.child(material.layer(radius));
        if !enabled {
            return panel;
        }
        let hover = material.clone();
        let press = material.clone();
        let release = material.clone();
        let focus_hover = focus.clone();
        let focus_up = focus.clone();
        let focus_out = focus.clone();
        let set = move |material: &MaterialState, target, cx: &mut App| {
            if self.reduced || cx.reduce_motion() {
                let entity = material.entity();
                let spec =
                    MaterialSpec::new(material.spec(target).params, entity.read(cx).spec().quality);
                entity.update(cx, |surface, cx| surface.set_spec(spec, cx));
            } else {
                material.animate_app(target, cx);
            }
        };
        use MaterialSurfaceState::*;
        panel
            .on_hover(move |inside, w, cx| {
                set(
                    &hover,
                    if *inside {
                        Hover
                    } else if focus_hover.is_focused(w) {
                        Focus
                    } else {
                        Idle
                    },
                    cx,
                );
            })
            .on_mouse_down(MouseButton::Left, move |_, _, cx| set(&press, Press, cx))
            .on_mouse_up(MouseButton::Left, move |_, w, cx| {
                set(
                    &release,
                    if focus_up.is_focused(w) { Focus } else { Hover },
                    cx,
                );
            })
            .on_mouse_up_out(MouseButton::Left, move |_, w, cx| {
                set(
                    &material,
                    if focus_out.is_focused(w) { Focus } else { Idle },
                    cx,
                );
            })
    }

    pub fn row(self, id: ElementId, role: Role, item: MenuItem, active: bool) -> Stateful<Div> {
        let palette = self.palette;
        let motion = ReliefMotion::default();
        let choice = role == Role::ListBoxOption;
        let ink = if active {
            palette.text
        } else {
            palette.text_muted
        };
        let mut row = div()
            .id(id)
            .relative()
            .role(role)
            .aria_label(item.label.clone())
            .aria_selected(active)
            .when(active && !item.disabled, |d| d.aria_active_descendant())
            .h(px(32.))
            .flex_shrink_0()
            .min_w_0()
            .px(px(if choice { 8. } else { 12. }))
            .flex()
            .items_center()
            .gap(px(if choice { 6. } else { 12. }))
            .line_height(px(20.))
            .text_size(px(self.metrics.body_size))
            .text_color(rgb(ink));
        if item.disabled {
            row = row
                .aria_description(crate::control_text("已禁用", "Disabled"))
                .block_mouse_except_scroll()
                .opacity(0.48);
        } else {
            row = row.cursor_pointer().relief_feedback(
                palette,
                active,
                self.reduced,
                ReliefKind::Inscription,
                motion.clone(),
            );
        }
        let text = motion.lettering(item.label, ink, palette);
        row = row.child(div().flex_1().min_w_0().child(motion.wrap(text)));
        if choice {
            row = row.child(Mark::Tick.element(palette, motion, active, !item.disabled));
        } else if !item.shortcut.is_empty() {
            let shortcut = motion.lettering(item.shortcut.clone(), palette.text_muted, palette);
            row = row.aria_keyshortcuts(item.shortcut).child(
                div()
                    .flex_none()
                    .text_size(px(self.metrics.meta_size))
                    .text_color(rgb(palette.text_muted))
                    .child(motion.wrap(shortcut)),
            );
        }
        row
    }
}

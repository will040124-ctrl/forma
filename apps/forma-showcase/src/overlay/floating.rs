use crate::{Showcase, ui};
use forma_ui::{Button, ButtonVariant, ControlMetrics, FloatingWindow, GlassSheet, GlassTier};
use gpui::{AnyElement, Context, Window, div, prelude::*, px};

use super::FLOATING;

fn position(size: (f32, f32), frame: (f32, f32), position: Option<(f32, f32)>) -> (f32, f32) {
    fn axis(viewport: f32, panel: f32, preferred: Option<f32>) -> f32 {
        let slack = (viewport - panel).max(0.);
        let gutter = 12_f32.min(slack / 2.);
        preferred
            .unwrap_or(slack / 2.)
            .clamp(gutter, slack - gutter)
    }
    (
        axis(size.0, frame.0, position.map(|p| p.0)),
        axis(size.1, frame.1, position.map(|p| p.1)),
    )
}

impl Showcase {
    pub(super) fn floating_panel(&self, w: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette();
        let m = ControlMetrics::DEFAULT;
        let size = w.viewport_size();
        let size = (f32::from(size.width), f32::from(size.height));
        let frame = ((size.0 - 24.).clamp(230., 368.), 192.);
        let (x, y) = position(size, frame, self.overlay.position);
        let finish = self.overlay.finish;
        // Use the same finish as the dialog on an app-owned colour sample.
        // The separate window and text keep their own theme contrast.
        let sample = div()
            .relative()
            .h(px(72.))
            .w_full()
            .rounded(px(m.control_radius))
            .overflow_hidden()
            .child(self.overlay.surface.clone())
            .child(
                GlassSheet::new("showcase:ov:sample".into(), GlassTier::Card)
                    .material(finish)
                    .radius(m.control_radius)
                    .reduced_motion(self.reduced)
                    .background(p),
            );
        let reset = Button::new("showcase:ov:window:center".into(), "居中")
            .variant(ButtonVariant::Secondary)
            .focus(&self.bank.get("overlay.window.center", cx))
            .on_click(cx.listener(|this, _, _, cx| {
                this.overlay.position = None;
                cx.notify();
            }))
            .into_animated_element(p, m, self.reduced);
        FloatingWindow::<Self>::new(
            "showcase:ov:window:panel".into(),
            "材质预览",
            x,
            y,
            frame.0,
            frame.1,
            &self.bank.get("overlay.window.body", cx),
            self.overlay.drag.clone(),
        )
        .reduced_motion(self.reduced)
        .on_move(move |this, dx, dy, _, cx| {
            let previous = position(size, frame, this.overlay.position);
            this.overlay.position = Some(position(
                size,
                frame,
                Some((previous.0 + dx, previous.1 + dy)),
            ));
            cx.notify();
        })
        .on_close(|this, _, cx| this.close_overlay(FLOATING, cx))
        .child(
            ui::column(10.).child(sample).child(
                ui::row(10.)
                    .child(ui::body(p, m, finish.name_zh()))
                    .child(div().flex_1())
                    .child(reset),
            ),
        )
        .into_element(p, m, cx)
        .on_mouse_down_out(cx.listener(|this, _, _, cx| this.close_overlay(FLOATING, cx)))
        .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titlebar_remains_reachable_after_drag_and_resize() {
        let panel = (368., 192.);
        assert_eq!(position((800., 600.), panel, None), (216., 204.));
        assert_eq!(
            position((800., 600.), panel, Some((-22., 1200.))),
            (12., 396.)
        );
        assert_eq!(position((380., 200.), panel, Some((300., 300.))), (6., 4.));
    }
}

//! Output settings dialog: material overlay driven by OverlayState.

use forma_ui::{Button, ButtonVariant, Dialog};
use gpui::{div, prelude::*, px, rgb, AnyElement, Context, ElementId, Window};

use crate::state::AppState;

impl AppState {
    pub fn render_settings(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let visible = self.overlay.read(cx).is_visible();
        if !visible {
            return div().into_any_element();
        }
        let palette = self.palette();
        let metrics = self.metrics();
        let progress = self.overlay.read(cx).progress();
        let focus = self.focus.get("hifi.dlg", cx);
        let close_focus = self.focus.get("hifi.dlg.close", cx);
        let mode = if self.snap.bit_perfect {
            "WASAPI 独占（符合直通条件）"
        } else {
            match self.snap.mode {
                forma_audio::OutputMode::Exclusive => "WASAPI 独占（非 bit-perfect）",
                forma_audio::OutputMode::Shared => "WASAPI 共享（非 bit-perfect）",
            }
        };
        let how = if self.snap.dsd_dop {
            "DoP 直通"
        } else if self.snap.mode == forma_audio::OutputMode::Exclusive {
            "独占输出"
        } else if self.snap.resampled {
            "应用内 sinc 重采样"
        } else {
            "系统混音"
        };
        let body = format!(
            "当前输出：{}\n源流 {} kHz · {} bit · {} ch\n输出流 {} kHz · {} bit · {}\n独占按 32f → 24 → 16 协商；失败时回退共享，采样率不匹配时在应用内重采样。",
            mode,
            self.snap.spec.sample_rate / 1000,
            self.snap.spec.bit_depth,
            self.snap.spec.channels,
            self.snap.output_rate / 1000,
            self.snap.output_bits,
            how
        );
        let close = Button::new(ElementId::Name("hifi:dlg.close".into()), "完成")
            .variant(ButtonVariant::Primary)
            .focus(&close_focus)
            .on_click(cx.listener(|this, _, _, cx| {
                this.overlay.update(cx, |o, cx| o.close(cx));
                cx.notify();
            }))
            .into_animated_element(palette, metrics, self.reduced);
        let mut dlg = Dialog::<Self>::new(ElementId::Name("hifi:dlg".into()), "输出设置", &focus)
            .reduced_motion(self.reduced)
            .body(body)
            .action(close)
            .transition(progress)
            .on_close(|this, _window, cx| {
                this.overlay.update(cx, |o, cx| o.close(cx));
                cx.notify();
            });
        if let Some(st) = self.dlg_state.clone() {
            dlg = dlg.material_state(st);
        }
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(0x00000066))
            .child(dlg.into_element(palette, metrics, cx))
            .into_any_element()
    }
}

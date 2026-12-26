use std::rc::Rc;

use forma_material::SurfaceMaterial;
use forma_theme::ControlPalette;
use gpui::{
    AnimationExt, App, Context, ElementId, Entity, FocusHandle, MouseButton, Render, Role,
    SpringAnimation, Window, div, prelude::*, px, rgb, rgba,
};

use crate::feedback::interaction;
use crate::icon::{Icon, IconKind};
use crate::support::{selection_spring, spring_playback, sub_id};
use crate::text_input::{TextInput, field_well};
use crate::{ControlFeedback, ControlLanguage, ReliefKind, ReliefMotion};

// Reserve the same text viewport for every finish, focus and loading state.
const SEARCH_CHROME: f32 = 13. + 9. + 17. + 2. * 7. + 24.;
const RADIUS: f32 = 10.;

/// Search field built on `TextInput`: a quiet leading mark, the input, and a
/// clear affordance. Editing and IME stay in the inner `TextInput`.
pub struct SearchInput {
    id: ElementId,
    input: Entity<TextInput>,
    clear_focus: FocusHandle,
    palette: ControlPalette,
    width: f32,
    query: String,
    material: SurfaceMaterial,
    reduced: bool,
    activity: f32,
    on_change: Option<Rc<dyn Fn(&str, &mut Window, &mut App)>>,
}

impl SearchInput {
    pub fn new(
        id: ElementId,
        placeholder: impl Into<String>,
        palette: ControlPalette,
        cx: &mut Context<Self>,
    ) -> Self {
        let width = 280.0;
        // The parent owns this editor. A strong back-reference in its
        // callback would keep every dismissed search field alive.
        let entity = cx.entity().downgrade();
        let input = cx.new(|cx| {
            TextInput::new(sub_id(&id, "input"), placeholder, palette, cx)
                .frameless(true)
                .width(width - SEARCH_CHROME)
        });
        input.update(cx, |input, _cx| {
            input.set_on_change(move |text, window, cx| {
                let _ = entity.update(cx, |this, cx| {
                    this.query = text.to_string();
                    if let Some(cb) = this.on_change.clone() {
                        cb(text, window, cx);
                    }
                    cx.notify();
                });
            });
        });
        Self {
            id,
            input,
            clear_focus: cx.focus_handle().tab_stop(true),
            palette,
            width,
            query: String::new(),
            material: SurfaceMaterial::CeramicMatte,
            reduced: false,
            activity: 0.,
            on_change: None,
        }
    }

    /// Use a translucent seat when mounted on a glass host.
    pub fn flat(mut self) -> Self {
        self.material = SurfaceMaterial::DewFrost;
        self
    }

    pub fn set_surface(&mut self, material: SurfaceMaterial, reduced: bool, cx: &mut Context<Self>) {
        if self.material != material || self.reduced != reduced {
            self.material = material;
            self.reduced = reduced;
            cx.notify();
        }
    }

    pub fn value(&self) -> &str {
        &self.query
    }

    /// Replace the visible query from the owning view, without firing an edit callback.
    pub fn set_query(&mut self, text: &str, cx: &mut Context<Self>) {
        self.query = text.to_owned();
        self.input.update(cx, |input, cx| input.set_value(text, cx));
        cx.notify();
    }

    pub fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.read(cx).focus_handle()
    }

    pub fn is_composing(&self, cx: &App) -> bool {
        self.input.read(cx).is_composing()
    }

    /// Preserve the live editor when switching languages.
    pub fn set_placeholder(&mut self, label: &'static str, cx: &mut Context<Self>) {
        if self.input.read(cx).placeholder().as_ref() != label {
            self.input.update(cx, |input, cx| input.set_placeholder(label, cx));
            cx.notify();
        }
    }

    pub fn set_palette(&mut self, palette: ControlPalette, cx: &mut Context<Self>) {
        if self.palette == palette {
            return;
        }
        self.palette = palette;
        self.input
            .update(cx, |input, cx| input.set_palette(palette, cx));
        cx.notify();
    }

    /// Loading brightens the lens. Ignore phase-only updates from the host.
    pub fn set_activity(&mut self, amount: f32, _phase: f32, cx: &mut Context<Self>) {
        let next = if amount.is_finite() { amount.clamp(0., 1.) } else { 0. };
        if next != self.activity {
            self.activity = next;
            cx.notify();
        }
    }

    pub fn set_width(&mut self, width: f32, cx: &mut Context<Self>) {
        let width = width.max(160.0);
        if (self.width - width).abs() < 0.5 {
            return;
        }
        self.width = width;
        self.input.update(cx, |input, cx| {
            input.set_width((self.width - SEARCH_CHROME).max(80.0), cx)
        });
        cx.notify();
    }

    pub fn set_on_change(&mut self, handler: impl Fn(&str, &mut Window, &mut App) + 'static) {
        self.on_change = Some(Rc::new(handler));
    }

    pub fn bind_change<V: 'static>(
        &mut self,
        entity: Entity<V>,
        handler: impl Fn(&mut V, &str, &mut Window, &mut Context<V>) + 'static,
    ) {
        self.on_change = Some(Rc::new(move |text, window, cx| {
            entity.update(cx, |this, cx| handler(this, text, window, cx));
        }));
    }

    pub fn set_error(&mut self, error: bool, cx: &mut Context<Self>) {
        self.input
            .update(cx, |input, cx| input.set_error(error, cx));
        cx.notify();
    }

    pub fn set_error_message(&mut self, message: impl Into<String>, cx: &mut Context<Self>) {
        let message = message.into();
        self.input
            .update(cx, |input, cx| input.set_error_message(message, cx));
        cx.notify();
    }

    pub fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Sending the child's change callback here would borrow this same
        // SearchInput again while its clear button is handling activation.
        self.input
            .update(cx, |input, cx| input.clear_silent(window, cx));
        self.query.clear();
        if let Some(cb) = self.on_change.clone() {
            cb("", window, cx);
        }
        cx.notify();
    }
}

impl Render for SearchInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = self.palette;
        let material = self.material;
        let input = self.input.clone();
        let focused_handle = self.input.read(cx).focus_handle();
        let is_focused = focused_handle.is_focused(window);
        let error = self.input.read(cx).has_error();
        let show_clear = !self.query.is_empty();
        let clear_motion = ReliefMotion::default();
        let reduced = self.reduced || cx.reduce_motion();
        let clear_label = match crate::control_language() {
            ControlLanguage::Chinese => "清空搜索",
            ControlLanguage::English => "Clear search",
            ControlLanguage::Japanese => "検索をクリア",
            ControlLanguage::German => "Suche leeren",
        };
        let focus_on_click = focused_handle.clone();

        div()
            .id(self.id.clone())
            .flex()
            .flex_row()
            .items_center()
            .gap(px(7.0))
            .w(px(self.width))
            .h(px(36.0))
            .pl(px(13.0))
            .pr(px(9.0))
            .relative()
            .rounded(px(RADIUS))
            .child(interaction(is_focused, reduced, move |b, state, w| {
                let well = field_well(!palette.is_dark(), material, state.hover, state.selection);
                forma_gpui::paint_surface_inset(w, b, RADIUS, well);
                if error || state.selection > 0.001 {
                    let ring = if error {
                        rgb(palette.error)
                    } else {
                        rgb(palette.focus_ring).opacity(0.82 * state.selection)
                    };
                    w.paint_quad(
                        gpui::outline(b, ring, Default::default()).corner_radii(px(RADIUS)),
                    );
                }
            }))
            .role(Role::SearchInput)
            .aria_label(self.input.read(cx).placeholder().clone())
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                focus_on_click.focus(window, cx);
            })
            .child(
                Icon::builtin(
                    IconKind::Search,
                    17.0,
                    if is_focused {
                        palette.accent
                    } else {
                        palette.glass_text_muted()
                    },
                )
                .alpha(0.82 + 0.18 * self.activity)
                .into_element(),
            )
            .child(div().flex_1().min_w_0().overflow_hidden().child(input))
            // Keep the text viewport fixed. Only the glyph fades out. An empty
            // search has no clear target, tab stop or pressed state.
            .child(
                div()
                    .id(sub_id(&self.id, "clear"))
                    .relative()
                    .flex_none()
                    .size(px(24.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(rgba(0))
                    .when(show_clear, |button| {
                        button
                            .role(Role::Button)
                            .aria_label(clear_label)
                            .track_focus(&self.clear_focus)
                            .tab_index(0)
                            .cursor_pointer()
                            .block_mouse_except_scroll()
                            .focus_visible(move |s| s.border_color(rgb(palette.focus_ring)))
                            .relief_feedback_with_focus(
                                palette,
                                false,
                                reduced,
                                ReliefKind::Inscription,
                                clear_motion.clone(),
                                &self.clear_focus,
                            )
                            // GPUI activates a focused button on key-up. Don't
                            // let the same key-down also open a search result.
                            .on_key_down(|event, _, cx| {
                                if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                                    cx.stop_propagation();
                                }
                            })
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.clear(window, cx);
                                focused_handle.focus(window, cx);
                            }))
                    })
                    .child(
                        div()
                            .size_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                clear_motion.wrap(
                                    Icon::builtin(IconKind::Close, 13., palette.text_muted)
                                        .relief(clear_motion.clone(), palette)
                                        .into_element(),
                                ),
                            )
                            .with_spring(
                                sub_id(&self.id, "clear-visibility"),
                                SpringAnimation::new(selection_spring())
                                    .to(if show_clear { 1.0_f32 } else { 0.0 })
                                    .playback(spring_playback(reduced))
                                    .with_epsilon(0.01),
                                |glyph, alpha| glyph.opacity(alpha.clamp(0., 1.)),
                            ),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{InputEvent, KeyUpEvent, Keystroke, TestAppContext, size};

    #[test]
    fn focus_deepens_the_inner_edge_without_covering_the_backdrop() {
        for light in [false, true] {
            for material in SurfaceMaterial::ALL {
                let rest = field_well(light, material, 0., 0.);
                let over = field_well(light, material, 1., 0.);
                let focus = field_well(light, material, 0., 1.);
                assert!(rest.occlusion < over.occlusion && over.occlusion < focus.occlusion);
                assert!(focus.coverage < rest.coverage && over.coverage < 0.21);
                assert_eq!(focus, field_well(light, material, 1., 1.));
            }
        }
    }

    #[gpui::test]
    fn search_finish_preserves_editor_focus_and_keyboard_clear(cx: &mut TestAppContext) {
        let win = cx.open_window(size(px(360.), px(110.)), |_, cx| {
            SearchInput::new(
                "test:search-finish".into(),
                "搜索",
                ControlPalette::LIGHT,
                cx,
            )
            .flat()
        });
        win.update(cx, |field, w, cx| {
            field.focus_handle(cx).focus(w, cx);
            field.set_query("海岸", cx);
            field.set_activity(1., 2., cx);
            field.set_surface(SurfaceMaterial::DichroicOpal, true, cx);
        })
        .unwrap();
        cx.run_until_parked();
        win.update(cx, |field, w, cx| {
            assert!(field.focus_handle(cx).is_focused(w));
            // A loading search must not reintroduce a line across the field.
            assert!(
                w.debug_path_bounds()
                    .iter()
                    .all(|b| b.size.width < px(220.))
            );
            w.focus_next(cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.simulate_keystrokes(win.into(), "enter");
        let any: gpui::AnyWindowHandle = win.into();
        any.update(cx, |_, w, cx| {
            let up = KeyUpEvent {
                keystroke: Keystroke::parse("enter").unwrap(),
            };
            w.dispatch_event(up.to_platform_input(), cx);
        })
        .unwrap();
        cx.run_until_parked();
        win.update(cx, |field, w, cx| {
            assert!(field.value().is_empty());
            assert!(field.focus_handle(cx).is_focused(w));
        })
        .unwrap();
    }
}

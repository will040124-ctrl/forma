use std::rc::Rc;

use forma_theme::ControlPalette;
use gpui::{
    App, Context, ElementId, Entity, FocusHandle, MouseButton, MouseDownEvent, Render, Role,
    Window, div, prelude::*, px, rgb, rgba,
};

use crate::icon::{Icon, IconKind};
use crate::support::{sub_id, well_finish};
use crate::text_input::TextInput;

/// Search field built on `TextInput`: a quiet leading mark, the input, and a
/// clear affordance. Editing and IME stay in the inner `TextInput`.
pub struct SearchInput {
    id: ElementId,
    input: Entity<TextInput>,
    palette: ControlPalette,
    width: f32,
    query: String,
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
                .width(width - 66.0)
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
            palette,
            width,
            query: String::new(),
            on_change: None,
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

    pub fn set_palette(&mut self, palette: ControlPalette, cx: &mut Context<Self>) {
        if self.palette == palette { return; }
        self.palette = palette;
        self.input.update(cx, |input, cx| input.set_palette(palette, cx));
        cx.notify();
    }

    pub fn set_width(&mut self, width: f32, cx: &mut Context<Self>) {
        let width = width.max(160.0);
        if (self.width - width).abs() < 0.5 {
            return;
        }
        self.width = width;
        self.input
            .update(cx, |input, cx| input.set_width((self.width - 66.0).max(80.0), cx));
        cx.notify();
    }

    pub fn set_on_change(
        &mut self,
        handler: impl Fn(&str, &mut Window, &mut App) + 'static,
    ) {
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
        // SearchInput again while its clear button is handling mouse-down.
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
        let elevation = palette.elevation();
        let input = self.input.clone();
        let focused_handle = self.input.read(cx).focus_handle();
        let is_focused = focused_handle.is_focused(window);
        let show_clear = !self.query.is_empty();
        let focus_on_click = focused_handle.clone();

        div()
            .id(self.id.clone())
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .w(px(self.width))
            .h(px(36.0))
            .pl(px(12.0))
            .pr(px(8.0))
            .rounded_full()
            .bg(if is_focused {
                rgba(elevation.cap_bg).into()
            } else {
                well_finish(rgba(elevation.well_bg), false)
            })
            .border_1()
            .border_color(if is_focused {
                rgb(palette.accent)
            } else {
                rgba(elevation.cap_border)
            })
            .hover(move |style| {
                if is_focused {
                    style
                } else {
                    style.bg(well_finish(rgba(elevation.well_hover), false))
                }
            })
            .role(Role::SearchInput)
            .aria_label("搜索")
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                focus_on_click.focus(window, cx);
            })
            .child(
                Icon::builtin(
                    IconKind::Search,
                    14.0,
                    if is_focused {
                        palette.accent
                    } else {
                        palette.glass_text_muted()
                    },
                )
                .alpha(if is_focused { 1.0 } else { 0.85 })
                .into_element(),
            )
            .child(div().flex_1().min_w_0().overflow_hidden().child(input))
            .when(show_clear, |row| {
                row.child(
                    div()
                        .id(sub_id(&self.id, "clear"))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .w(px(20.0))
                        .h(px(20.0))
                        .rounded_full()
                        .bg(rgba(elevation.well_hover))
                        .cursor_pointer()
                        .hover(move |style| style.bg(rgba(elevation.cap_border)))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(
                                move |this: &mut SearchInput,
                                      _: &MouseDownEvent,
                                      window: &mut Window,
                                      cx: &mut Context<SearchInput>| {
                                    cx.stop_propagation();
                                    this.clear(window, cx);
                                    focused_handle.focus(window, cx);
                                },
                            ),
                        )
                        .child(Icon::builtin(IconKind::Close, 10.5, palette.text_muted).into_element()),
                )
            })
    }
}

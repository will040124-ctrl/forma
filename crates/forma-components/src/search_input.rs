use std::rc::Rc;

use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{
    App, Context, ElementId, Entity, FocusHandle, MouseButton, MouseDownEvent, Render, Role,
    Window, div, prelude::*, px, rgb,
};

use crate::support::sub_id;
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
        let entity = cx.entity();
        let input = cx.new(|cx| {
            TextInput::new(sub_id(&id, "input"), placeholder, palette, cx).width(width - 36.0)
        });
        input.update(cx, |input, _cx| {
            input.bind_change(entity, |this: &mut SearchInput, text, window, cx| {
                this.query = text.to_string();
                if let Some(cb) = this.on_change.clone() {
                    cb(text, window, cx);
                }
                cx.notify();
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
            .update(cx, |input, cx| input.set_width(self.width - 36.0, cx));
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
        self.input.update(cx, |input, cx| input.clear(window, cx));
        cx.notify();
    }
}

impl Render for SearchInput {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = self.palette;
        let metrics = ControlMetrics::DEFAULT;
        let input = self.input.clone();
        let focused = self.input.read(cx).focus_handle();
        let show_clear = !self.query.is_empty();
        let clear_input = self.input.clone();

        div()
            .id(self.id.clone())
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.0))
            .w(px(self.width))
            .role(Role::SearchInput)
            .aria_label("搜索")
            .child(
                div()
                    .flex_none()
                    .text_size(px(metrics.body_size))
                    .text_color(rgb(palette.text_muted))
                    .child("⌕"),
            )
            .child(div().flex_1().child(input))
            .when(show_clear, |row| {
                row.child(
                    div()
                        .id(sub_id(&self.id, "clear"))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .w(px(22.0))
                        .h(px(22.0))
                        .rounded(px(5.0))
                        .text_size(px(metrics.body_size))
                        .text_color(rgb(palette.text_muted))
                        .cursor_pointer()
                        .hover(move |style| style.bg(rgb(palette.surface_hover)))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(
                                move |this: &mut SearchInput,
                                      _: &MouseDownEvent,
                                      window: &mut Window,
                                      cx: &mut Context<SearchInput>| {
                                    clear_input.update(cx, |input, cx| input.clear(window, cx));
                                    focused.focus(window, cx);
                                    this.query.clear();
                                    cx.notify();
                                },
                            ),
                        )
                        .child("×"),
                )
            })
    }
}

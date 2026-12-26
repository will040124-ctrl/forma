use std::{
    ops::Range,
    rc::Rc,
};

use forma_interaction::TextEdit;
use forma_material::{SurfaceInset, SurfaceMaterial};
use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{
    App, Bounds, Context, Element, ElementId, ElementInputHandler, Entity, EntityInputHandler,
    FocusHandle, GlobalElementId, KeyDownEvent, LayoutId, MouseButton, MouseDownEvent, PaintQuad,
    Pixels, Render, Role, ShapedLine, SharedString, Style, TextRun, UTF16Selection, UnderlineStyle,
    Window, canvas, div, fill, point, prelude::*, px, relative, rgb, rgba, size,
};

use crate::feedback::interaction;

/// A search field and a standalone text editor share one shallow cut.
/// The parent of a frameless editor owns the entire surface.
pub(crate) fn field_well(
    light: bool,
    material: SurfaceMaterial,
    hover: f32,
    focus: f32,
) -> SurfaceInset {
    let mut well = SurfaceInset::instrument(light, material);
    // Focus brings the text forward while deepening the upper inner edge.
    let over = hover * (1. - focus);
    well.coverage *= 0.86 + 0.12 * over - 0.20 * focus;
    well.occlusion *= 0.90 + 0.19 * over + 0.36 * focus;
    well.softness = 3.6 + 0.45 * focus;
    well
}

/// Single-line input that owns its editing state, caret, selection and IME
/// bridge. Parents bind change/submit handlers to their own entities.
pub struct TextInput {
    id: ElementId,
    edit: TextEdit,
    placeholder: SharedString,
    focus: FocusHandle,
    palette: ControlPalette,
    material: SurfaceMaterial,
    reduced: bool,
    width: f32,
    frameless: bool,
    disabled: bool,
    error: bool,
    error_message: Option<String>,
    text_color: u32,
    muted_color: u32,
    last_layout: Option<ShapedLine>,
    last_bounds: Option<Bounds<Pixels>>,
    on_change: Option<Rc<dyn Fn(&str, &mut Window, &mut App)>>,
    on_submit: Option<Rc<dyn Fn(&str, &mut Window, &mut App)>>,
}

impl TextInput {
    pub fn new(
        id: ElementId,
        placeholder: impl Into<String>,
        palette: ControlPalette,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            id,
            edit: TextEdit::new(),
            placeholder: placeholder.into().into(),
            focus: cx.focus_handle(),
            palette,
            material: SurfaceMaterial::CeramicMatte,
            reduced: false,
            width: 260.0,
            frameless: false,
            disabled: false,
            error: false,
            error_message: None,
            text_color: palette.text,
            muted_color: palette.text_muted,
            last_layout: None,
            last_bounds: None,
            on_change: None,
            on_submit: None,
        }
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = width.max(80.0);
        self
    }

    /// Removes the outer box chrome so a composite field (`SearchInput`) can
    /// wrap the input cleanly inside a single unified container.
    pub fn frameless(mut self, frameless: bool) -> Self {
        self.frameless = frameless;
        self
    }

    pub fn set_width(&mut self, width: f32, cx: &mut Context<Self>) {
        let next = width.max(80.0);
        if (self.width - next).abs() < 0.01 {
            return;
        }
        self.width = next;
        cx.notify();
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn error(mut self, error: bool) -> Self {
        self.error = error;
        self
    }

    pub fn set_error(&mut self, error: bool, cx: &mut Context<Self>) {
        self.error = error;
        cx.notify();
    }

    pub(crate) fn has_error(&self) -> bool {
        self.error
    }

    pub fn error_message(mut self, message: impl Into<String>) -> Self {
        self.error_message = Some(message.into());
        self.error = true;
        self
    }

    pub fn set_error_message(
        &mut self,
        message: impl Into<String>,
        cx: &mut Context<Self>,
    ) {
        self.error_message = Some(message.into());
        self.error = true;
        cx.notify();
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.focus.clone()
    }

    pub fn value(&self) -> &str {
        &self.edit.content
    }

    pub fn is_composing(&self) -> bool {
        self.edit.marked.is_some()
    }

    pub fn set_value(&mut self, text: &str, cx: &mut Context<Self>) {
        // Setting a field replaces all content, including any marked IME range.
        self.edit = TextEdit::new();
        self.edit.replace_utf16(None, text);
        cx.notify();
    }

    pub fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.clear_silent(window, cx);
        self.fire_change(window, cx);
    }

    pub(crate) fn clear_silent(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Clearing replaces the entire document, even with an empty caret
        // selection or a marked IME range.
        self.edit = TextEdit::new();
        window.notify_text_input_changed(&self.focus);
        window.notify_text_selection_changed(&self.focus);
        cx.notify();
    }

    /// Update the hint without interrupting composition, selection or undo.
    pub fn set_placeholder(&mut self, label: &'static str, cx: &mut Context<Self>) {
        if self.placeholder.as_ref() != label {
            self.placeholder = label.into();
            cx.notify();
        }
    }

    pub fn placeholder(&self) -> &SharedString {
        &self.placeholder
    }

    pub fn set_palette(&mut self, palette: ControlPalette, cx: &mut Context<Self>) {
        if self.palette == palette {
            return;
        }
        self.palette = palette;
        self.text_color = palette.text;
        self.muted_color = palette.text_muted;
        cx.notify();
    }

    /// Change the mounting surface without replacing the live editor or
    /// disturbing its selection, undo history or marked composition.
    pub fn set_surface(
        &mut self,
        material: SurfaceMaterial,
        reduced: bool,
        cx: &mut Context<Self>,
    ) {
        if self.material != material || self.reduced != reduced {
            self.material = material;
            self.reduced = reduced;
            cx.notify();
        }
    }

    pub fn set_on_change(
        &mut self,
        handler: impl Fn(&str, &mut Window, &mut App) + 'static,
    ) {
        self.on_change = Some(Rc::new(handler));
    }

    pub fn set_on_submit(
        &mut self,
        handler: impl Fn(&str, &mut Window, &mut App) + 'static,
    ) {
        self.on_submit = Some(Rc::new(handler));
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

    pub fn bind_submit<V: 'static>(
        &mut self,
        entity: Entity<V>,
        handler: impl Fn(&mut V, &str, &mut Window, &mut Context<V>) + 'static,
    ) {
        self.on_submit = Some(Rc::new(move |text, window, cx| {
            entity.update(cx, |this, cx| handler(this, text, window, cx));
        }));
    }

    fn fire_change(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.edit.content.clone();
        if let Some(cb) = self.on_change.clone() {
            cb(&text, window, cx);
        }
    }

    fn fire_submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.edit.content.clone();
        if let Some(cb) = self.on_submit.clone() {
            cb(&text, window, cx);
        }
    }

    fn handle_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled {
            return;
        }
        let key = event.keystroke.key.as_str();
        // A composition belongs to the input method. Do not cycle focus
        // through a dialog, submit its form or dismiss it under a candidate.
        if self.is_composing() && matches!(key, "tab" | "enter" | "escape") {
            cx.stop_propagation();
            return;
        }
        let shift = event.keystroke.modifiers.shift;
        let control = event.keystroke.modifiers.control;
        let mut content_changed = false;
        let mut selection_changed = false;
        match key {
            "left" => {
                if shift {
                    let previous = self.edit.previous_boundary(self.edit.cursor());
                    self.edit.select_to(previous);
                    selection_changed = true;
                } else if self.edit.selected.is_empty() {
                    let previous = self.edit.previous_boundary(self.edit.cursor());
                    self.edit.move_to(previous);
                    selection_changed = true;
                } else {
                    let start = self.edit.selected.start;
                    self.edit.move_to(start);
                    selection_changed = true;
                }
            }
            "right" => {
                if shift {
                    let next = self.edit.next_boundary(self.edit.cursor());
                    self.edit.select_to(next);
                    selection_changed = true;
                } else if self.edit.selected.is_empty() {
                    let next = self.edit.next_boundary(self.edit.cursor());
                    self.edit.move_to(next);
                    selection_changed = true;
                } else {
                    let end = self.edit.selected.end;
                    self.edit.move_to(end);
                    selection_changed = true;
                }
            }
            "home" => {
                if shift {
                    self.edit.select_to(0);
                } else {
                    self.edit.move_to(0);
                }
                selection_changed = true;
            }
            "end" => {
                let len = self.edit.content.len();
                if shift {
                    self.edit.select_to(len);
                } else {
                    self.edit.move_to(len);
                }
                selection_changed = true;
            }
            "backspace" => {
                if self.edit.selected.is_empty() {
                    let previous = self.edit.previous_boundary(self.edit.cursor());
                    if previous == self.edit.cursor() {
                        window.play_system_bell();
                        return;
                    }
                    self.edit.select_to(previous);
                }
                self.edit.replace_utf16(None, "");
                content_changed = true;
            }
            "delete" => {
                if self.edit.selected.is_empty() {
                    let next = self.edit.next_boundary(self.edit.cursor());
                    if next == self.edit.cursor() {
                        window.play_system_bell();
                        return;
                    }
                    self.edit.select_to(next);
                }
                self.edit.replace_utf16(None, "");
                content_changed = true;
            }
            "a" | "A" if control => {
                self.edit.select_all();
                selection_changed = true;
            }
            "c" | "C" if control => {
                if !self.edit.selected.is_empty() {
                    let text = self.edit.content[self.edit.selected.clone()].to_string();
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
                }
            }
            "x" | "X" if control => {
                if !self.edit.selected.is_empty() {
                    let text = self.edit.content[self.edit.selected.clone()].to_string();
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
                    self.edit.replace_utf16(None, "");
                    content_changed = true;
                }
            }
            "v" | "V" if control => {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    self.edit.replace_utf16(None, &text);
                    content_changed = true;
                }
            }
            "enter" => {
                self.fire_submit(window, cx);
                cx.notify();
                return;
            }
            _ => {}
        }
        if content_changed || selection_changed {
            if content_changed {
                window.notify_text_input_changed(&self.focus);
                self.fire_change(window, cx);
            }
            window.notify_text_selection_changed(&self.focus);
            cx.notify();
        }
    }
}

impl EntityInputHandler for TextInput {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.edit.range_from_utf16(&range_utf16);
        actual_range.replace(self.edit.range_to_utf16(&range));
        Some(self.edit.text_for_utf16(&range_utf16))
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.edit.selected_utf16(),
            reversed: self.edit.reversed,
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.edit.marked_utf16()
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.edit.unmark();
        window.notify_text_input_changed(&self.focus);
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.edit.replace_utf16(range_utf16, text);
        window.notify_text_input_changed(&self.focus);
        self.fire_change(window, cx);
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.edit
            .replace_and_mark_utf16(range_utf16, new_text, new_selected_range_utf16);
        window.notify_text_input_changed(&self.focus);
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let layout = self.last_layout.as_ref()?;
        if layout.text.as_ref() != self.edit.content {
            return None;
        }
        let range = self.edit.range_from_utf16(&range_utf16);
        Some(Bounds::from_corners(
            point(
                bounds.left() + layout.x_for_index(range.start),
                bounds.top(),
            ),
            point(
                bounds.left() + layout.x_for_index(range.end),
                bounds.bottom(),
            ),
        ))
    }

    fn selection_bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Bounds<Pixels>> {
        self.bounds_for_range(range_utf16, bounds, window, cx)
            .into_iter()
            .collect()
    }

    fn character_index_for_point(
        &mut self,
        point: gpui::Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        let line_point = self.last_bounds?.localize(&point)?;
        let layout = self.last_layout.as_ref()?;
        if layout.text.as_ref() != self.edit.content {
            return None;
        }
        let utf8_index = layout.closest_index_for_x(line_point.x);
        Some(self.edit.offset_to_utf16(utf8_index))
    }

    fn set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.edit.selected = self.edit.range_from_utf16(&range_utf16);
        self.edit.reversed = false;
        window.notify_text_selection_changed(&self.focus);
        cx.notify();
    }

    fn text_length_utf16(
        &mut self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.edit.len_utf16())
    }
}

impl Render for TextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = self.palette;
        let metrics = ControlMetrics::DEFAULT;
        let focus = self.focus.clone();
        let disabled = self.disabled;
        let error = self.error;
        let error_message = self.error_message.clone();
        self.text_color = palette.text;
        self.muted_color = palette.text_muted;

        let focused = !disabled && self.focus.is_focused(window);
        let mut root = div()
            .id(self.id.clone())
            .relative()
            .flex()
            .flex_row()
            .items_center()
            .w(px(self.width))
            .h(px(if self.frameless { 30.0 } else { 34.0 }))
            .px(px(if self.frameless { 2.0 } else { 11.0 }))
            .text_size(px(metrics.body_size))
            .role(Role::TextInput)
            .aria_label(self.placeholder.clone())
            .aria_description(if error {
                error_message.clone().unwrap_or_else(|| crate::control_text("输入有误", "Invalid input").to_string())
            } else {
                String::new()
            });
        if !self.frameless {
            let light = !palette.is_dark();
            let material = self.material;
            let reduced = self.reduced || cx.reduce_motion();
            // Keep the original text viewport at all times. The transparent
            // pixel is reserved for keyboard focus and validation only.
            root = root
                .rounded(px(9.0))
                .border_1()
                .border_color(if error {
                    rgb(palette.error)
                } else if focused {
                    rgb(palette.accent)
                } else {
                    rgba(0)
                })
                .when(!disabled && !error, |field| {
                    field.focus_visible(move |style| style.border_color(rgb(palette.focus_ring)))
                });
            root = if disabled {
                root.child(
                    canvas(
                        |_, _, _| (),
                        move |b, _, w, _| {
                            let well = field_well(light, material, 0., 0.);
                            forma_gpui::paint_surface_inset(w, b, 9., well);
                        },
                    )
                    .absolute()
                    .inset_0(),
                )
            } else {
                root.child(interaction(focused, reduced, move |b, state, w| {
                    let well = field_well(light, material, state.hover, state.selection);
                    forma_gpui::paint_surface_inset(w, b, 9., well);
                }))
            };
        }

        if disabled {
            root = root.opacity(0.45);
        } else {
            root = root
                .track_focus(&self.focus.clone().tab_stop(true))
                .on_mouse_down(
                    MouseButton::Left,
                    move |_: &MouseDownEvent, window: &mut Window, cx: &mut App| {
                        focus.focus(window, cx);
                    },
                )
                .on_key_down(cx.listener(
                    |this, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>| {
                        this.handle_key(event, window, cx);
                    },
                ));
        }

        let input = root.child(TextInputElement { view: cx.entity() });
        if error {
            if let Some(message) = error_message {
                return div()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(input)
                    .child(
                        div()
                            .text_size(px(metrics.meta_size))
                            .text_color(rgb(palette.error))
                            .child(message),
                    )
                    .into_any_element();
            }
        }
        input.into_any_element()
    }
}

struct TextInputElement {
    view: Entity<TextInput>,
}

struct TextInputPaint {
    line: Option<ShapedLine>,
    cursor: Option<PaintQuad>,
    selection: Option<PaintQuad>,
}

impl Element for TextInputElement {
    type RequestLayoutState = ();
    type PrepaintState = TextInputPaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        style.size.height = window.line_height().into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let input = self.view.read(cx);
        let content = input.edit.content.clone();
        let selected_range = input.edit.selected.clone();
        let cursor_offset = input.edit.cursor().min(content.len());
        let marked_range = input.edit.marked.clone();
        let style = window.text_style();

        let (display_text, text_color) = if content.is_empty() {
            (input.placeholder.clone(), rgba(input.muted_color << 8 | 0xff).into())
        } else {
            (SharedString::from(content.clone()), rgba(input.text_color << 8 | 0xff).into())
        };

        let run = TextRun {
            len: display_text.len(),
            font: style.font(),
            color: text_color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let runs = if let Some(marked_range) = marked_range.as_ref() {
            vec![
                TextRun {
                    len: marked_range.start.min(display_text.len()),
                    ..run.clone()
                },
                TextRun {
                    len: (marked_range.end - marked_range.start).min(display_text.len()),
                    underline: Some(UnderlineStyle {
                        color: Some(run.color),
                        thickness: px(1.0),
                        wavy: false,
                    }),
                    ..run.clone()
                },
                TextRun {
                    len: display_text.len().saturating_sub(marked_range.end),
                    ..run
                },
            ]
            .into_iter()
            .filter(|run| run.len > 0)
            .collect()
        } else {
            vec![run]
        };

        let font_size = style.font_size.to_pixels(window.rem_size());
        let line = window
            .text_system()
            .shape_line(display_text, font_size, &runs, None);

        let cursor_x = line.x_for_index(cursor_offset);
        let (selection, cursor) = if selected_range.is_empty() {
            (
                None,
                Some(fill(
                    Bounds::new(
                        point(bounds.left() + cursor_x, bounds.top()),
                        size(px(1.5), bounds.bottom() - bounds.top()),
                    ),
                    rgb(input.text_color),
                )),
            )
        } else {
            (
                Some(fill(
                    Bounds::from_corners(
                        point(
                            bounds.left() + line.x_for_index(selected_range.start),
                            bounds.top(),
                        ),
                        point(
                            bounds.left() + line.x_for_index(selected_range.end),
                            bounds.bottom(),
                        ),
                    ),
                    rgba(input.text_color << 8 | 0x33),
                )),
                None,
            )
        };

        TextInputPaint {
            line: Some(line),
            cursor,
            selection,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let (focus, disabled) = {
            let input = self.view.read(cx);
            (input.focus.clone(), input.disabled)
        };
        if !disabled {
            window.handle_input(
                &focus,
                ElementInputHandler::new(bounds, self.view.clone()),
                cx,
            );
        }
        if let Some(selection) = prepaint.selection.take() {
            window.paint_quad(selection);
        }
        let line = prepaint.line.take().unwrap();
        line.paint(
            bounds.origin,
            window.line_height(),
            gpui::TextAlign::Left,
            None,
            window,
            cx,
        )
        .unwrap();

        if focus.is_focused(window) {
            if let Some(cursor) = prepaint.cursor.take() {
                window.paint_quad(cursor);
            }
        }

        self.view.update(cx, |view, _cx| {
            view.last_layout = Some(line);
            view.last_bounds = Some(bounds);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui::test]
    fn changing_finish_preserves_ime_selection_focus_and_viewport(cx: &mut gpui::TestAppContext) {
        let win = cx.open_window(size(px(340.), px(96.)), |_, cx| {
            TextInput::new("test:input-surface".into(), "曲名", ControlPalette::LIGHT, cx)
        });
        win.update(cx, |field, w, cx| {
            field.focus_handle().focus(w, cx);
            field.set_value("A", cx);
            field.replace_and_mark_text_in_range(None, "海🌊", Some(1..3), w, cx);
        })
        .unwrap();
        cx.run_until_parked();
        let viewport = win
            .update(cx, |field, _, cx| {
                let viewport = field.last_bounds.unwrap();
                field.set_surface(SurfaceMaterial::DichroicOpal, true, cx);
                field.set_palette(ControlPalette::DARK, cx);
                field.set_error(true, cx);
                viewport
            })
            .unwrap();
        cx.run_until_parked();
        win.update(cx, |field, w, cx| {
            assert!(field.focus_handle().is_focused(w));
            assert!(field.has_error() && field.is_composing());
            assert_eq!(field.value(), "A海🌊");
            assert_eq!(field.edit.marked_utf16(), Some(1..4));
            assert_eq!(field.edit.selected_utf16(), 2..4);
            assert_eq!(field.last_bounds, Some(viewport));
            field.replace_text_in_range(None, "海岸", w, cx);
            assert_eq!(field.value(), "A海岸");
            assert!(!field.is_composing());
        })
        .unwrap();
    }
}

//! Token-driven scroll container. The caller owns the `ScrollModel` and
//! applies the deltas this component reports; the component renders the
//! content at `-offset` plus a floating 10 px track / 4 px thumb.
//!
//! Wheel and keyboard input are reported as *deltas*, never as absolute
//! offsets, so the caller's `ScrollModel` stays the single source of truth for
//! clamping. The track click is the one seek, expressed as the delta needed to
//! reach the clicked position.

use std::{cell::Cell, marker::PhantomData, rc::Rc};

use forma_interaction::ScrollModel;
use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{
    AnyElement, Context, Div, ElementId, FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent,
    ScrollDelta, ScrollEvent, Stateful, Window, canvas, div, prelude::*, px, rgb, rgba,
};

/// Pixels scrolled per wheel line and per arrow key.
const LINE_HEIGHT: f32 = 40.0;
/// Platform pixel deltas are converted to lines with this line height.
const PIXELS_PER_LINE: f32 = 36.0;
/// Arrow-key step.
const KEY_STEP: f32 = 40.0;
/// Page keys move a fraction of the viewport.
const PAGE_FRACTION: f32 = 0.9;
/// Wheel hit area width.
const TRACK_WIDTH: f32 = 10.0;
/// Visible thumb width.
const THUMB_WIDTH: f32 = 4.0;
/// Shortest thumb, so a long document still has a grabbable handle.
const THUMB_MIN_LEN: f32 = 28.0;
/// Horizontal inset of the content column.
const CONTENT_INSET_LEFT: f32 = 8.0;
/// Right inset reserves the scrollbar gutter.
const CONTENT_INSET_RIGHT: f32 = 26.0;
/// Fallback viewport before `size` is called.
const DEFAULT_SIZE: f32 = 320.0;

pub struct ScrollArea<V> {
    id: ElementId,
    scroll: ScrollModel,
    focus: FocusHandle,
    width: f32,
    height: f32,
    content_height: f32,
    children: Vec<AnyElement>,
    on_scroll: Rc<dyn Fn(&mut V, f32, &mut Window, &mut Context<V>)>,
    _view: PhantomData<fn(&mut V)>,
}

impl<V: 'static> ScrollArea<V> {
    pub fn new(
        id: ElementId,
        scroll: ScrollModel,
        focus: &FocusHandle,
        on_scroll: impl Fn(&mut V, f32, &mut Window, &mut Context<V>) + 'static,
    ) -> Self {
        Self {
            id,
            scroll,
            focus: focus.clone(),
            width: DEFAULT_SIZE,
            height: DEFAULT_SIZE,
            content_height: 0.0,
            children: Vec::new(),
            on_scroll: Rc::new(on_scroll),
            _view: PhantomData,
        }
    }

    pub fn size(mut self, width: f32, height: f32) -> Self {
        self.width = width.max(1.0);
        self.height = height.max(1.0);
        self
    }

    /// Logical height of the content column. The caller feeds the same value
    /// into its `ScrollModel`; it is not clamped here.
    pub fn content_height(mut self, content_height: f32) -> Self {
        self.content_height = content_height.max(0.0);
        self
    }

    pub fn child(mut self, child: impl IntoElement + 'static) -> Self {
        self.children.push(child.into_any_element());
        self
    }

    pub fn into_element(
        self,
        palette: ControlPalette,
        metrics: ControlMetrics,
        cx: &mut Context<V>,
    ) -> Stateful<Div> {
        let container_id = self.id.clone();
        let focus = self.focus.clone();
        let scroll = self.scroll;
        let on_scroll = self.on_scroll.clone();
        let width = self.width;
        let height = self.height;
        let offset = scroll.offset;
        let max_offset = scroll.max_offset();
        let content_height = self.content_height;
        let (thumb_start, thumb_len) = scroll.thumb(height, THUMB_MIN_LEN);
        let origin = Rc::new(Cell::new(0.0));

        let mut content = div()
            .absolute()
            .left(px(CONTENT_INSET_LEFT))
            .right(px(CONTENT_INSET_RIGHT))
            .top(px(-offset))
            .flex()
            .flex_col()
            .min_h(px(content_height));
        for child in self.children {
            content = content.child(child);
        }

        let mut container = div()
            .id(container_id.clone())
            .relative()
            .w(px(width))
            .h(px(height))
            .overflow_hidden()
            .rounded(px(metrics.card_radius))
            .bg(rgb(palette.card))
            .border_1()
            .border_color(rgba(0x00000000))
            .focus_visible(move |style| style.border_color(rgb(palette.focus_ring)))
            .track_focus(&focus)
            .tab_index(0)
            .on_scroll({
                let on_scroll = on_scroll.clone();
                cx.listener(
                    move |view: &mut V,
                          event: &ScrollEvent,
                          window: &mut Window,
                          cx: &mut Context<V>| {
                        // A wheel-down event arrives as a negative delta.
                        let lines = match event.delta {
                            ScrollDelta::Lines(delta) => delta.y,
                            ScrollDelta::Pixels(delta) => f32::from(delta.y) / PIXELS_PER_LINE,
                        };
                        on_scroll(view, -lines * LINE_HEIGHT, window, cx);
                        cx.stop_propagation();
                    },
                )
            })
            .on_key_down({
                let on_scroll = on_scroll.clone();
                cx.listener(
                    move |view: &mut V,
                          event: &KeyDownEvent,
                          window: &mut Window,
                          cx: &mut Context<V>| {
                        let delta = match event.keystroke.key.as_str() {
                            "down" => KEY_STEP,
                            "up" => -KEY_STEP,
                            "pagedown" => height * PAGE_FRACTION,
                            "pageup" => -height * PAGE_FRACTION,
                            "home" => -offset,
                            "end" => max_offset - offset,
                            _ => return,
                        };
                        on_scroll(view, delta, window, cx);
                    },
                )
            })
            .child(content);

        // Background canvas records the window-space origin for track seeking.
        let origin_paint = origin.clone();
        container = container.child(
            canvas(
                move |bounds, _, _| bounds,
                move |_outer, bounds, _window, _| {
                    origin_paint.set(f32::from(bounds.origin.y));
                },
            )
            .absolute()
            .size_full(),
        );

        // Floating scrollbar: 10 px hit area, 4 px thumb.
        let seek_origin = origin.clone();
        container = container.child(
            div()
                .id(ElementId::Name(format!("{container_id:?}:track").into()))
                .absolute()
                .right(px(2.0))
                .top(px(0.0))
                .w(px(TRACK_WIDTH))
                .h(px(height))
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, {
                    let on_scroll = on_scroll.clone();
                    cx.listener(
                        move |view: &mut V,
                              event: &MouseDownEvent,
                              window: &mut Window,
                              cx: &mut Context<V>| {
                            let local = f32::from(event.position.y) - seek_origin.get();
                            let ratio = (local / height.max(1.0)).clamp(0.0, 1.0);
                            let target = ratio * max_offset;
                            // Seeking is reported as a delta, like every other
                            // scroll input.
                            on_scroll(view, target - offset, window, cx);
                        },
                    )
                })
                .child(
                    div()
                        .absolute()
                        .left(px((TRACK_WIDTH - THUMB_WIDTH) * 0.5))
                        .top(px(thumb_start))
                        .w(px(THUMB_WIDTH))
                        .h(px(thumb_len))
                        .rounded_full()
                        .bg(rgba(palette.focus_ring << 8 | 0x59)),
                ),
        );

        container
    }
}

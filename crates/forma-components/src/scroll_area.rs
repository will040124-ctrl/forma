//! Token-driven scroll container. The caller owns the `ScrollModel` and
//! applies the deltas this component reports; the component renders the
//! content at `-offset` plus a floating 10 px track / 4 px thumb.
//!
//! Wheel and keyboard input are reported as *deltas*, never as absolute
//! offsets, so the caller's `ScrollModel` stays the single source of truth for
//! clamping. The track click is the one seek, expressed as the delta needed to
//! reach the clicked position.

mod thumb;
pub(crate) use thumb::scrollbar;

use std::{marker::PhantomData, rc::Rc};

use forma_interaction::ScrollModel;
use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{
    AnyElement, Context, Div, ElementId, FocusHandle, KeyDownEvent, ScrollDelta, ScrollEvent,
    Stateful, Window, div, prelude::*, px, rgb, rgba,
};

/// Pixels scrolled per wheel line and per arrow key.
const LINE_HEIGHT: f32 = 40.0;
/// Platform pixel deltas are converted to lines with this line height.
const PIXELS_PER_LINE: f32 = 36.0;
/// Arrow-key step.
const KEY_STEP: f32 = 40.0;
/// Page keys move a fraction of the viewport.
const PAGE_FRACTION: f32 = 0.9;
/// Horizontal inset of the content column.
const CONTENT_INSET_LEFT: f32 = 8.0;
/// Right inset reserves the scrollbar gutter.
const CONTENT_INSET_RIGHT: f32 = 26.0;
/// Fallback viewport before `size` is called.
const DEFAULT_SIZE: f32 = 320.0;

fn hint_geometry(view: f32, overflow: f32, offset: f32, track: f32) -> Option<(f32, f32)> {
    // Ignore fractional rounding when a sheet fits exactly.
    if view <= 0. || track <= 0. || overflow < 1. {
        return None;
    }
    let mut model = ScrollModel::new(view, view + overflow);
    model.scroll_to(-offset);
    Some(model.thumb(track, 22.))
}

/// Passive position marker for native GPUI overflow views. Place beside the
/// viewport, inside a relative parent. It never competes for wheel or pointer
/// events and follows the current frame's scroll position without a timer.
pub fn scroll_hint(scroll: &gpui::ScrollHandle, palette: ControlPalette) -> gpui::Canvas<()> {
    let scroll = scroll.clone();
    gpui::canvas(
        |_, _, _| (),
        move |b, _, win, _| {
            let Some((top, length)) = hint_geometry(
                scroll.bounds().size.height.into(),
                scroll.max_offset().y.into(),
                scroll.offset().y.into(),
                b.size.height.into(),
            ) else {
                return;
            };
            let origin = gpui::point(b.origin.x, b.origin.y + px(top));
            let bounds = gpui::Bounds::new(origin, gpui::size(b.size.width, px(length)));
            let ink = rgba((palette.text_muted << 8) | 110);
            win.paint_quad(gpui::fill(bounds, ink).corner_radii(px(2.)));
        },
    )
    .absolute()
    .top_0()
    .bottom_0()
    .w(px(3.))
}

#[test]
fn scroll_hint_hides_fit_and_tracks_real_overflow_to_the_last_row() {
    assert_eq!(hint_geometry(0., 32., 0., 0.), None);
    assert_eq!(hint_geometry(320., 0., 0., 320.), None);
    assert_eq!(hint_geometry(320., 0.4, 0., 320.), None);
    assert_eq!(hint_geometry(300., 300., 4., 280.), Some((0., 140.)));
    assert_eq!(hint_geometry(300., 300., -150., 280.), Some((70., 140.)));
    assert_eq!(hint_geometry(300., 300., -400., 280.), Some((140., 140.)));
    assert_eq!(hint_geometry(200., 1800., -1800., 200.), Some((178., 22.)));
}

pub struct ScrollArea<V> {
    id: ElementId,
    scroll: ScrollModel,
    focus: FocusHandle,
    width: f32,
    height: f32,
    content_height: f32,
    reduced: bool,
    children: Vec<AnyElement>,
    on_scroll: Rc<dyn Fn(&mut V, f32, &mut Window, &mut Context<V>)>,
    on_wheel: Option<Rc<dyn Fn(&mut V, f32, &mut Window, &mut Context<V>)>>,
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
            reduced: false,
            children: Vec::new(),
            on_scroll: Rc::new(on_scroll),
            on_wheel: None,
            _view: PhantomData,
        }
    }

    pub fn size(mut self, width: f32, height: f32) -> Self {
        self.width = width.max(1.0);
        self.height = height.max(1.0);
        self
    }

    pub fn reduced_motion(mut self, reduced: bool) -> Self {
        self.reduced = reduced;
        self
    }

    /// Only the wheel can impart inertia to a deck. Direct track, thumb
    /// and keyboard commands always go to its ordinary scroll handler.
    pub(crate) fn on_wheel(
        mut self,
        handler: impl Fn(&mut V, f32, &mut Window, &mut Context<V>) + 'static,
    ) -> Self {
        self.on_wheel = Some(Rc::new(handler));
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
        let inertial = self.on_wheel.is_some();
        let width = self.width;
        let height = self.height;
        let offset = scroll.offset;
        let max_offset = scroll.max_offset();
        let content_height = self.content_height;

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
            .border_1()
            .border_color(rgba(0x00000000))
            .focus_visible(move |style| style.border_color(rgb(palette.focus_ring)))
            .track_focus(&focus.clone().tab_stop(true))
            .tab_index(0)
            .child(crate::list::data_well(palette, metrics.card_radius, &focus))
            .on_scroll({
                let on_wheel = self.on_wheel.unwrap_or_else(|| on_scroll.clone());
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
                        if max_offset <= 0. || lines == 0. {
                            return;
                        }
                        on_wheel(view, -lines * LINE_HEIGHT, window, cx);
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
                        if max_offset > 0. {
                            on_scroll(view, delta, window, cx);
                            cx.stop_propagation();
                        }
                    },
                )
            })
            .child(content);

        if max_offset > 0. {
            // Multiple pointer moves may arrive before the next render.
            // Each delta starts at the last reported target, not the frame's
            // original scroll offset.
            let cursor = std::cell::Cell::new(offset);
            container = container.child(scrollbar(
                &container_id,
                scroll,
                height,
                palette,
                self.reduced,
                &focus,
                cx.listener(move |view, ratio: &Option<f32>, window, cx| {
                    // Grabbing a moving thumb arrests wheel inertia even
                    // before the first move. Plain areas keep silent.
                    let Some(ratio) = *ratio else {
                        if inertial && scroll.velocity != 0. {
                            on_scroll(view, 0., window, cx);
                        }
                        return;
                    };
                    // The public scroll-area callback reports logical deltas.
                    let target = ratio * max_offset;
                    let delta = target - cursor.replace(target);
                    if delta != 0. {
                        on_scroll(view, delta, window, cx);
                    }
                }),
            ));
        }
        container
    }
}

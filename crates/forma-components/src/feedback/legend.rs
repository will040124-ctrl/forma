//! Only the printed legend follows the push stroke. Hit testing, baseline
//! measurement and keyboard focus stay in their original layout slot.
use gpui::{
    AnyElement, App, Bounds, Div, Element, ElementId, FontWeight, GlobalElementId,
    InspectorElementId, LayoutId, Pixels, ScaledPixels, SharedString, TransformationMatrix,
    Visibility, Window, div, point, prelude::*,
};
use std::{cell::Cell, rc::Rc};

#[derive(Clone, Default)]
pub(crate) struct Travel(Rc<Cell<f32>>);

impl Travel {
    /// Use the same type scale on fixed-size command and selection keys.
    pub(crate) fn key_font_size(height: f32) -> f32 {
        if height >= 46. {
            15.
        } else if height >= 40. {
            14.
        } else if height >= 32. {
            13.
        } else {
            11.5
        }
    }

    /// Reserve the selected weight's advance even while a key is up. Only
    /// the visible copy inherits the current weight. Both strings are
    /// anonymous so the parent key remains the sole accessibility target.
    pub(crate) fn stable_label(label: impl Into<SharedString>) -> Div {
        let label = label.into();
        let mut measure = div()
            .min_w_0()
            .overflow_hidden()
            .whitespace_nowrap()
            .font_weight(FontWeight::SEMIBOLD)
            .child(label.clone());
        measure.style().visibility = Some(Visibility::Hidden);
        div()
            .relative()
            .min_w_0()
            .max_w_full()
            .child(measure)
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .truncate()
                    .text_center()
                    .child(label),
            )
    }

    pub fn set(&self, dy: f32) {
        self.0.set(dy);
    }

    pub fn wrap<E: IntoElement>(&self, content: E) -> impl IntoElement + use<E> {
        Legend {
            travel: self.clone(),
            child: content.into_any_element(),
        }
    }
}

struct Legend {
    travel: Travel,
    child: AnyElement,
}

impl Element for Legend {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        w: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.child.request_layout(w, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        w: &mut Window,
        cx: &mut App,
    ) {
        self.child.prepaint(w, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        w: &mut Window,
        cx: &mut App,
    ) {
        // Whole pixels keep ClearType stems sharp throughout a small stroke.
        let dy = (self.travel.0.get() * w.scale_factor()).round();
        if dy == 0. {
            self.child.paint(w, cx);
        } else {
            let transform =
                TransformationMatrix::unit().translate(point(ScaledPixels(0.), ScaledPixels(dy)));
            w.with_paint_transform(transform, |w| self.child.paint(w, cx));
        }
    }
}

#[cfg(test)]
#[gpui::test]
fn stable_label_keeps_neighbours_in_place(cx: &mut gpui::TestAppContext) {
    use gpui::{px, size};

    let cx = cx.add_empty_window();
    let mut layout = |width, weight, stroke| {
        let slots = Rc::new(Cell::new(None));
        let captured = slots.clone();
        let travel = Travel::default();
        travel.set(stroke);
        cx.draw(point(px(0.), px(0.)), size(px(width), px(36.)), |_, _| {
            div()
                .w(px(width))
                .flex()
                .items_center()
                .font_weight(weight)
                .child(div().size(px(13.)).flex_none())
                .child(travel.wrap(Travel::stable_label("Harman")))
                .child(div().size(px(24.)).flex_none())
                .on_children_prepainted(move |items, _, _| {
                    captured.set(Some((items[0], items[1], items[2])));
                })
        });
        slots.get().unwrap()
    };
    for width in [280., 56.] {
        let selected = layout(width, FontWeight::SEMIBOLD, 1.25);
        assert_eq!(selected, layout(width, FontWeight::MEDIUM, 0.));
        assert_eq!(selected, layout(width, FontWeight::NORMAL, 0.));
        assert!(selected.1.size.width > px(0.));
        assert!(selected.2.right() <= px(width));
    }
}

#[cfg(test)]
#[gpui::test]
fn ceramic_keys_keep_equal_hit_targets_and_skip_disabled_commands(cx: &mut gpui::TestAppContext) {
    use crate::{Button, Chip, ChipGroup, ChipSelection};
    use forma_theme::{ControlMetrics, ControlPalette};
    use gpui::{Context, Render, px, size};

    struct Row(Rc<Cell<usize>>);
    impl Render for Row {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let p = ControlPalette::LIGHT;
            let m = ControlMetrics::DEFAULT;
            let mut row = div().size_full().flex().items_start();
            for (index, id) in ["disabled", "reset"].into_iter().enumerate() {
                let hit = self.0.clone();
                row = row.child(
                    Button::new(id.into(), "Reset")
                        .ceramic_size(94., 42.)
                        .disabled(index == 0)
                        .on_click(move |_, _, _| hit.set(index + 1))
                        .into_animated_element(p, m, true),
                );
            }
            let chips = ["Off", "Harman"].into_iter().enumerate().map(|(i, label)| {
                let hit = self.0.clone();
                Chip::new(label, i == 1, move |_, _, _| hit.set(i + 3))
            });
            row.child(
                ChipGroup::new("group".into(), "Preset", chips.collect())
                    .key_size(94., 42.)
                    .segmented(true)
                    .selection(ChipSelection::Single)
                    .into_animated_element(p, m, true),
            )
            .on_children_prepainted(|b, _, _| {
                assert_eq!(b[0].size, size(px(94.), px(42.)));
                assert_eq!(b[1].size, b[0].size);
                assert_eq!(b[2].size, size(px(188.), px(42.)));
            })
        }
    }

    let hit = Rc::new(Cell::new(0));
    let (_, cx) = cx.add_window_view(|_, _| Row(hit.clone()));
    // The last two points straddle the seam between different-length labels.
    for (x, expected) in [(47., 0), (141., 2), (277., 3), (287., 4)] {
        cx.simulate_click(point(px(x), px(21.)), Default::default());
        assert_eq!(hit.get(), expected);
    }
}

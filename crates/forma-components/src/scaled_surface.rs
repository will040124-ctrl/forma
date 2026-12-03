//! A subtree laid out once at a fixed design size and painted with a
//! continuous transform. Layout never re-runs while the target rect changes.

use gpui::{
    App, AnyElement, Bounds, Edges, Element, GlobalElementId, InspectorElementId, IntoElement,
    LayoutId, Pixels, Position, ScaledPixels, Size, Style, TransformationMatrix, Window, div,
    point, prelude::*, px, size,
};

pub struct ScaledSurface {
    child: AnyElement,
    design: Size<Pixels>,
    live: Size<Pixels>,
}

impl ScaledSurface {
    pub fn new(design: Size<Pixels>, live: Size<Pixels>, content: impl IntoElement) -> Self {
        let child = div()
            .absolute()
            .left_0()
            .top_0()
            .w(px(f32::from(design.width).max(1.0)))
            .h(px(f32::from(design.height).max(1.0)))
            .child(content)
            .into_any_element();
        Self { child, design, live }
    }
}

impl Element for ScaledSurface {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<gpui::ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let child_layout = self.child.request_layout(window, cx);
        let mut style = Style::default();
        style.size = gpui::Size {
            width: px(f32::from(self.live.width).max(1.0)).into(),
            height: px(f32::from(self.live.height).max(1.0)).into(),
        };
        (window.request_layout(style, [child_layout], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _state: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        self.child.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _state: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let matrix = surface_matrix(bounds, self.design, window.scale_factor());
        window.with_paint_transform(matrix, |window| self.child.paint(window, cx));
    }
}

/// Paints a subtree whose geometry changes every frame without snapping its
    /// layout or primitives to the device pixel grid.
    pub struct SubpixelSurface {
        child: AnyElement,
        paint_unsnapped: bool,
    }

    impl SubpixelSurface {
        /// Keeps both layout and painted primitives fractional.
        pub fn new(content: impl IntoElement) -> Self {
            Self {
                child: content.into_any_element(),
                paint_unsnapped: true,
            }
        }

        /// Keeps the layout fractional while leaving text and thin controls
        /// on the device pixel grid.
        pub fn layout_only(content: impl IntoElement) -> Self {
            Self {
                child: content.into_any_element(),
                paint_unsnapped: false,
            }
        }
    }

    impl Element for SubpixelSurface {
        type RequestLayoutState = ();
        type PrepaintState = ();

        fn id(&self) -> Option<gpui::ElementId> {
            None
        }

        fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
            None
        }

        fn request_layout(
            &mut self,
            _id: Option<&GlobalElementId>,
            _inspector_id: Option<&InspectorElementId>,
            window: &mut Window,
            cx: &mut App,
        ) -> (LayoutId, Self::RequestLayoutState) {
            let child_layout = gpui::with_subpixel_layout(|| {
                self.child.request_layout(window, cx)
            });
            window.mark_subpixel_subtree(child_layout);
            let mut style = Style::default();
            style.position = Position::Absolute;
            style.inset = Edges {
                top: px(0.0).into(),
                right: px(0.0).into(),
                bottom: px(0.0).into(),
                left: px(0.0).into(),
            };
            (window.request_layout(style, [child_layout], cx), ())
        }

        fn prepaint(
            &mut self,
            _id: Option<&GlobalElementId>,
            _inspector_id: Option<&InspectorElementId>,
            _bounds: Bounds<Pixels>,
            _state: &mut Self::RequestLayoutState,
            window: &mut Window,
            cx: &mut App,
        ) -> Self::PrepaintState {
            self.child.prepaint(window, cx);
        }

        fn paint(
            &mut self,
            _id: Option<&GlobalElementId>,
            _inspector_id: Option<&InspectorElementId>,
            _bounds: Bounds<Pixels>,
            _state: &mut Self::RequestLayoutState,
            _prepaint: &mut Self::PrepaintState,
            window: &mut Window,
            cx: &mut App,
        ) {
            if self.paint_unsnapped {
                window.with_unsnapped_paint(|window| self.child.paint(window, cx));
            } else {
                self.child.paint(window, cx);
            }
        }
    }

/// Scale a design-space layer around the surface origin so it fills `bounds`.
fn surface_matrix(
    bounds: Bounds<Pixels>,
    design: Size<Pixels>,
    factor: f32,
) -> TransformationMatrix {
    let design_w = f32::from(design.width).max(1.0);
    let design_h = f32::from(design.height).max(1.0);
    let live_w = f32::from(bounds.size.width).max(1.0);
    let live_h = f32::from(bounds.size.height).max(1.0);
    let scale = size(live_w / design_w, live_h / design_h);
    let origin = point(
        ScaledPixels(f32::from(bounds.origin.x) * factor),
        ScaledPixels(f32::from(bounds.origin.y) * factor),
    );
    TransformationMatrix::unit()
        .translate(origin)
        .scale(scale)
        .translate(point(ScaledPixels(-origin.x.0), ScaledPixels(-origin.y.0)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Bounds, px};

    #[test]
    fn scales_design_space_around_surface_origin() {
        let bounds = Bounds {
            origin: point(px(10.0), px(20.0)),
            size: size(px(200.0), px(300.0)),
        };
        let design = size(px(100.0), px(100.0));
        let matrix = surface_matrix(bounds, design, 2.0);
        // Design-local (10, 10) is (40, 60) in physical pixels at 2x; the
        // surface fills 2x/3x at physical origin (20, 40).
        assert_eq!(
            matrix.apply(point(px(40.0), px(60.0))),
            point(px(60.0), px(100.0))
        );
    }
}
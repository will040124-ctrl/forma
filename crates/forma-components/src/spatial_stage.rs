use std::rc::Rc;

use forma_layout::MorphRect;
use forma_spatial::{SemanticLevel, SemanticZoom, SpatialCanvas};
use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{AnyElement, Context, ElementId, FocusHandle, Render, Window, div, prelude::*};

use crate::spatial_viewport::{SpatialItem, SpatialTicker, SpatialViewport};

/// Zoom that fits `rect` plus `padding` on every side into `viewport`, clamped
/// to the canvas limits. Shared by the stateful stage and callers that own their
/// own `SpatialCanvas`.
pub fn fit_zoom(
    viewport: [f32; 2],
    rect: MorphRect,
    padding: f32,
    min_zoom: f32,
    max_zoom: f32,
) -> f32 {
    let padding = padding.max(0.0);
    let w = (rect.w + padding * 2.0).max(1.0);
    let h = (rect.h + padding * 2.0).max(1.0);
    let fit = (viewport[0] / w).min(viewport[1] / h);
    if !fit.is_finite() {
        return min_zoom;
    }
    fit.clamp(min_zoom, max_zoom)
}

/// Turnkey spatial stage: owns the camera, its ticker and the hysteretic
/// semantic level. Callers only provide items and optionally a level-aware
/// detail renderer.
pub struct SpatialStage {
    id: ElementId,
    canvas: SpatialCanvas,
    ticker: SpatialTicker,
    reduced: bool,
    semantic: SemanticZoom,
    items: Vec<SpatialItem>,
    selected: Option<u64>,
    focus: FocusHandle,
    palette: ControlPalette,
    width: f32,
    height: f32,
    follow_zoom: Option<f32>,
    selection_scale: f32,
    transparent_bg: bool,
    detail: Option<Rc<dyn Fn(u64, SemanticLevel) -> AnyElement>>,
    on_select: Option<Rc<dyn Fn(&mut Context<Self>, u64)>>,
    on_activate: Option<Rc<dyn Fn(&mut Context<Self>, u64)>>,
}

impl SpatialStage {
    pub fn new(
        cx: &mut Context<Self>,
        id: ElementId,
        canvas: SpatialCanvas,
        items: Vec<SpatialItem>,
        palette: ControlPalette,
    ) -> Self {
        let mut semantic = SemanticZoom::new([0.7, 1.2, 2.0], 0.06);
        semantic.update(canvas.camera().zoom);
        Self {
            id,
            canvas,
            ticker: SpatialTicker::new(),
            reduced: false,
            semantic,
            items,
            selected: None,
            focus: cx.focus_handle(),
            palette,
            width: 760.0,
            height: 420.0,
            follow_zoom: None,
            selection_scale: 1.0,
            transparent_bg: false,
            detail: None,
            on_select: None,
            on_activate: None,
        }
    }

    pub fn size(mut self, width: f32, height: f32) -> Self {
        self.width = width.max(100.0);
        self.height = height.max(100.0);
        self
    }

    /// Resize the camera and its hit target together. Preserve the visible
    /// horizontal span and world-space centre after a user pan or zoom.
    pub fn set_viewport(&mut self, width: f32, height: f32, cx: &mut Context<Self>) {
        if !width.is_finite() || !height.is_finite() { return; }
        let size = [width.max(100.), height.max(100.)];
        if size == [self.width, self.height] && size == self.canvas.viewport { return; }
        let ratio = size[0] / self.canvas.viewport[0].max(1.);
        [self.width, self.height] = size;
        self.canvas.viewport = size;
        self.canvas.zoom_to(self.canvas.zoom.target * ratio);
        self.settle_camera();
        cx.notify();
    }

    pub fn semantic_zoom(mut self, thresholds: [f32; 3], band: f32) -> Self {
        self.semantic = SemanticZoom::new(thresholds, band);
        self.semantic.update(self.canvas.camera().zoom);
        self
    }

    pub fn reduced_motion(mut self, reduced: bool) -> Self {
        self.reduced = reduced;
        if reduced {
            self.settle_camera();
        }
        self
    }

    fn settle_camera(&mut self) {
        self.canvas.settle_to_target();
        self.semantic.update(self.canvas.camera().zoom);
    }

    pub fn set_reduced_motion(&mut self, reduced: bool, cx: &mut Context<Self>) {
        if self.reduced != reduced {
            self.reduced = reduced;
            if reduced || cx.reduce_motion() {
                self.settle_camera();
            }
            cx.notify();
        }
    }

    pub fn follow_selection(mut self, zoom: f32) -> Self {
        self.follow_zoom = Some(zoom.max(0.01));
        self
    }

    pub fn selection_scale(mut self, scale: f32) -> Self {
        self.selection_scale = scale.clamp(1.0, 1.5);
        self
    }

    pub fn transparent_background(mut self, transparent: bool) -> Self {
        self.transparent_bg = transparent;
        self
    }

    pub fn detail(
        mut self,
        detail: impl Fn(u64, SemanticLevel) -> AnyElement + 'static,
    ) -> Self {
        self.detail = Some(Rc::new(detail));
        self
    }

    pub fn on_select(
        mut self,
        handler: impl Fn(&mut Context<Self>, u64) + 'static,
    ) -> Self {
        self.on_select = Some(Rc::new(handler));
        self
    }

    pub fn on_activate(
        mut self,
        handler: impl Fn(&mut Context<Self>, u64) + 'static,
    ) -> Self {
        self.on_activate = Some(Rc::new(handler));
        self
    }

    pub fn selected(&self) -> Option<u64> {
        self.selected
    }

    pub fn level(&self) -> SemanticLevel {
        self.semantic.level()
    }

    pub fn zoom(&self) -> f32 {
        self.canvas.camera().zoom
    }

    /// Zoom the camera is springing toward. Differs from [`zoom`](Self::zoom)
    /// until the spring settles.
    pub fn zoom_target(&self) -> f32 {
        self.canvas.zoom.target
    }

    /// Continuous tier weights at the current camera zoom, for content that
    /// crossfades between tiers instead of switching on [`level`](Self::level).
    pub fn blend(&self) -> forma_spatial::SemanticBlend {
        self.semantic.blend(self.zoom())
    }

    pub fn blend_widths(mut self, widths: [f32; 3]) -> Self {
        self.semantic.set_blend_widths(widths);
        self
    }

    /// Centers `rect` and zooms so it fits the viewport with `padding` on every
    /// side, clamped to the canvas limits. Callers never clamp the camera by hand.
    pub fn focus_rect(&mut self, rect: MorphRect, padding: f32, cx: &mut Context<Self>) {
        let zoom = fit_zoom(
            self.canvas.viewport,
            rect,
            padding,
            self.canvas.min_zoom,
            self.canvas.max_zoom,
        );
        self.canvas.focus(rect.center(), zoom);
        self.semantic.update(zoom);
        if self.reduced || cx.reduce_motion() {
            self.settle_camera();
        }
        cx.notify();
    }

    pub fn set_palette(&mut self, palette: ControlPalette, cx: &mut Context<Self>) {
        self.palette = palette;
        cx.notify();
    }

    /// Sets the camera target and re-evaluates the hysteretic level. Useful for
    /// presets and tests; interaction normally drives this through `on_canvas`.
    pub fn set_zoom(&mut self, zoom: f32, cx: &mut Context<Self>) {
        self.canvas.zoom_to(zoom);
        self.semantic.update(self.canvas.zoom.target);
        if self.reduced || cx.reduce_motion() {
            self.settle_camera();
        }
        cx.notify();
    }
}

impl Render for SpatialStage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let reduced = self.reduced || cx.reduce_motion();
        if reduced {
            self.settle_camera();
        } else {
            self.ticker.tick(&mut self.canvas, window);
            self.semantic.update(self.canvas.camera().zoom);
        }

        let detail = self.detail.clone();
        let on_select = self.on_select.clone();
        let on_activate = self.on_activate.clone();
        let viewport = SpatialViewport::<Self>::new(
            self.id.clone(),
            self.canvas,
            self.items.clone(),
            &self.focus,
            |this, next, _, cx| {
                if this.canvas == next {
                    return;
                }
                this.canvas = next;
                this.semantic.update(next.camera().zoom);
                cx.notify();
            },
        )
        .size(self.width, self.height)
        .reduced_motion(reduced)
        .level(self.semantic.level())
        .selection_scale(self.selection_scale)
        .transparent_background(self.transparent_bg)
        .selected(self.selected);
        let viewport = if let Some(zoom) = self.follow_zoom {
            viewport.follow_selection(zoom)
        } else {
            viewport
        };
        let viewport = if let Some(detail) = detail {
            viewport.detail(move |id, level| detail(id, level))
        } else {
            viewport
        };
        let viewport = viewport
            .on_select(move |this, id, _, cx| {
                this.selected = Some(id);
                if let Some(handler) = on_select.as_ref() {
                    handler(cx, id);
                }
                cx.notify();
            });
        let viewport = if let Some(handler) = on_activate {
            viewport.on_activate(move |_, id, _, cx| handler(cx, id))
        } else {
            viewport
        };

        div()
            .flex()
            .flex_col()
            .child(viewport.into_element(self.palette, ControlMetrics::DEFAULT, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use forma_layout::MorphRect;
    use gpui::TestAppContext;

    fn canvas(zoom: f32) -> SpatialCanvas {
        SpatialCanvas::new([400.0, 240.0], zoom, [200.0, 120.0], 0.2, 4.0)
    }

    fn items() -> Vec<SpatialItem> {
        vec![SpatialItem::new(1, MorphRect::new(40.0, 40.0, 120.0, 80.0)).label("一")]
    }

    #[gpui::test]
    fn a_pan_cannot_activate_and_an_enlarged_item_is_clickable_to_its_edge(cx: &mut TestAppContext) {
        use gpui::{MouseButton, point, px};
        use std::cell::Cell;

        let selections = Rc::new(Cell::new(0));
        let activations = Rc::new(Cell::new(0));
        let (_, window) = cx.add_window_view(|_, cx| {
            let choose = selections.clone();
            let open = activations.clone();
            SpatialStage::new(cx, "stage".into(), canvas(1.), items(), ControlPalette::LIGHT)
                .size(400., 240.)
                .selection_scale(1.25)
                .reduced_motion(true)
                .on_select(move |_, _| choose.set(choose.get() + 1))
                .on_activate(move |_, _| open.set(open.get() + 1))
        });
        let center = point(px(100.), px(80.));
        window.simulate_click(center, Default::default());
        assert_eq!(selections.get(), 1);
        let left = MouseButton::Left;
        window.simulate_mouse_down(center, left, Default::default());
        window.simulate_mouse_move(point(px(116.), px(80.)), left, Default::default());
        window.simulate_mouse_move(center, left, Default::default());
        window.simulate_mouse_up(center, left, Default::default());
        assert_eq!(activations.get(), 0);
        window.simulate_click(point(px(170.), px(80.)), Default::default());
        assert_eq!(activations.get(), 1);
        window.simulate_keystrokes("enter");
        assert_eq!(activations.get(), 2);
        assert_eq!(selections.get(), 1);
    }

    #[gpui::test]
    fn motion_switch_stops_zoom_and_center_without_losing_target(cx: &mut TestAppContext) {
        let stage = cx.new(|cx| {
            SpatialStage::new(cx, "stage".into(), canvas(1.), items(), ControlPalette::DARK)
        });
        stage.update(cx, |stage, cx| {
            let rect = stage.items[0].rect;
            stage.focus_rect(rect, 20., cx);
            assert_ne!(stage.zoom(), stage.zoom_target());
            stage.set_reduced_motion(true, cx);
            assert_eq!(stage.zoom(), stage.zoom_target());
            assert_eq!(stage.canvas.center_now(), rect.center());
            assert!(!stage.canvas.step(1. / 60.));
            stage.set_zoom(1.35, cx);
            assert_eq!(stage.zoom(), 1.35);
            stage.set_reduced_motion(false, cx);
            stage.set_zoom(2., cx);
            assert!(stage.canvas.step(1. / 60.));
        });
    }

    #[gpui::test]
    fn level_follows_zoom_with_hysteresis(cx: &mut TestAppContext) {
        let stage = cx.new(|cx| {
            SpatialStage::new(
                cx,
                ElementId::Name("test:stage".into()),
                canvas(0.5),
                items(),
                ControlPalette::DARK,
            )
            .semantic_zoom([0.7, 1.2, 2.0], 0.06)
        });
        assert_eq!(stage.update(cx, |stage, _| stage.level()), SemanticLevel::Collection);

        stage.update(cx, |stage, cx| stage.set_zoom(1.5, cx));
        assert_eq!(stage.update(cx, |stage, _| stage.level()), SemanticLevel::Detail);

        stage.update(cx, |stage, cx| stage.set_zoom(1.16, cx));
        assert_eq!(
            stage.update(cx, |stage, _| stage.level()),
            SemanticLevel::Detail,
            "hysteresis should keep the tier until 1.2 - band"
        );

        stage.update(cx, |stage, cx| stage.set_zoom(1.1, cx));
        assert_eq!(stage.update(cx, |stage, _| stage.level()), SemanticLevel::Object);
    }

    #[test]
    fn fit_zoom_uses_the_tighter_axis() {
        let rect = MorphRect::new(0.0, 0.0, 200.0, 100.0);
        // Padded box is 240x140: width allows 400/240, height allows 240/140.
        // The width axis is tighter, so it wins.
        let zoom = fit_zoom([400.0, 240.0], rect, 20.0, 0.2, 4.0);
        assert!((zoom - 400.0 / 240.0).abs() < 1e-4, "got {zoom}");
    }

    #[test]
    fn fit_zoom_respects_canvas_limits() {
        let tiny = MorphRect::new(0.0, 0.0, 1.0, 1.0);
        assert_eq!(fit_zoom([400.0, 240.0], tiny, 0.0, 0.2, 4.0), 4.0);
        let huge = MorphRect::new(0.0, 0.0, 4000.0, 4000.0);
        assert_eq!(fit_zoom([400.0, 240.0], huge, 0.0, 0.2, 4.0), 0.2);
    }

    #[test]
    fn fit_zoom_survives_degenerate_input() {
        let zero = MorphRect::new(0.0, 0.0, 0.0, 0.0);
        assert_eq!(fit_zoom([0.0, 0.0], zero, 0.0, 0.2, 4.0), 0.2);
        assert_eq!(fit_zoom([400.0, 240.0], zero, -50.0, 0.2, 4.0), 4.0);
    }

    #[gpui::test]
    fn focus_rect_centers_and_fits(cx: &mut TestAppContext) {
        let stage = cx.new(|cx| {
            SpatialStage::new(
                cx,
                ElementId::Name("test:focus".into()),
                canvas(1.0),
                items(),
                ControlPalette::DARK,
            )
        });
        let rect = MorphRect::new(300.0, 180.0, 120.0, 80.0);
        stage.update(cx, |stage, cx| stage.focus_rect(rect, 20.0, cx));
        let target = stage.update(cx, |stage, _| stage.zoom_target());
        let expected = fit_zoom([400.0, 240.0], rect, 20.0, 0.2, 4.0);
        assert!(
            (target - expected).abs() < 1e-4,
            "focus_rect should retarget to the fit zoom {expected}, got {target}"
        );
        assert!(target > 1.0, "focusing a small rect should zoom in");
    }
}

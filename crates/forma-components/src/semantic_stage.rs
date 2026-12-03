use std::rc::Rc;

use forma_spatial::{SemanticLevel, SemanticZoom};
use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{AnyElement, Context, ElementId, Render, Role, Window, div, prelude::*, px, rgb, rgba};

/// Stateful semantic-zoom stage. Owns the hysteretic tier machine; callers feed
/// continuous zoom and provide content per discrete level.
pub struct SemanticStage {
    id: ElementId,
    zoom: f32,
    semantic: SemanticZoom,
    content: Option<Rc<dyn Fn(SemanticLevel) -> AnyElement>>,
    palette: ControlPalette,
    width: f32,
    height: f32,
}

impl SemanticStage {
    pub fn new(semantic: SemanticZoom, palette: ControlPalette) -> Self {
        Self {
            id: ElementId::Name("semantic-stage".into()),
            zoom: 0.0,
            semantic,
            content: None,
            palette,
            width: 640.0,
            height: 420.0,
        }
    }

    pub fn id(mut self, id: ElementId) -> Self {
        self.id = id;
        self
    }

    pub fn size(mut self, width: f32, height: f32) -> Self {
        self.width = width.max(100.0);
        self.height = height.max(100.0);
        self
    }

    pub fn content(mut self, content: impl Fn(SemanticLevel) -> AnyElement + 'static) -> Self {
        self.content = Some(Rc::new(content));
        self
    }

    /// Feeds continuous zoom through hysteresis. Returns true when the tier
    /// changed.
    pub fn set_zoom(&mut self, zoom: f32, cx: &mut Context<Self>) -> bool {
        self.zoom = zoom;
        let changed = self.semantic.update(zoom);
        cx.notify();
        changed
    }

    pub fn level(&self) -> SemanticLevel {
        self.semantic.level()
    }

    pub fn raw_level(&self) -> SemanticLevel {
        self.semantic.raw_level(self.zoom)
    }

    /// Continuous tier weights at the current zoom. Use this instead of
    /// [`level`](Self::level) when content crossfades rather than switches.
    pub fn blend(&self) -> forma_spatial::SemanticBlend {
        self.semantic.blend(self.zoom)
    }

    pub fn set_blend_widths(&mut self, widths: [f32; 3]) {
        self.semantic.set_blend_widths(widths);
    }

    pub fn zoom(&self) -> f32 {
        self.zoom
    }
}

impl Render for SemanticStage {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let level = self.semantic.level();
        let raw = self.semantic.raw_level(self.zoom);
        let label = match level {
            SemanticLevel::Collection => "集合",
            SemanticLevel::Object => "对象",
            SemanticLevel::Detail => "详情",
            SemanticLevel::Focus => "专注",
        };
        let mut root = div()
            .id(self.id.clone())
            .role(Role::Group)
            .aria_label("语义缩放舞台")
            .relative()
            .w(px(self.width))
            .h(px(self.height))
            .overflow_hidden()
            .bg(rgb(self.palette.canvas));
        if let Some(content) = &self.content {
            root = root.child(content(level));
        }
        let metrics = ControlMetrics::DEFAULT;
        root.child(
            div()
                .absolute()
                .right(px(10.0))
                .top(px(10.0))
                .px(px(8.0))
                .py(px(5.0))
                .rounded(px(6.0))
                .bg(rgba(self.palette.canvas << 8 | 0xbb))
                .text_size(px(metrics.meta_size))
                .text_color(rgb(self.palette.text_muted))
                .child(format!(
                    "{label} · z {:.2} · raw {}",
                    self.zoom,
                    match raw {
                        SemanticLevel::Collection => "集合",
                        SemanticLevel::Object => "对象",
                        SemanticLevel::Detail => "详情",
                        SemanticLevel::Focus => "专注",
                    }
                )),
        )
    }
}
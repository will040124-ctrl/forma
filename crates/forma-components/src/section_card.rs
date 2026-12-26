use crate::{GlassSheet, instrument_panel};
use forma_material::SurfaceMaterial;
use forma_theme::{ControlMetrics, ControlPalette, RadiusScale};
use gpui::{
    AnyElement, Div, ElementId, FontWeight, Role, Stateful, div, prelude::*, px, rgb, rgba,
};

enum Background {
    Classic,
    Plain,
    Instrument(SurfaceMaterial),
    Sheet(GlassSheet),
}

/// Group related rows. Choose a single background owner when embedding
/// the group in a translucent page or a freestanding popover.
pub struct SectionCard {
    id: ElementId,
    title: String,
    rows: Vec<AnyElement>,
    background: Background,
}

impl SectionCard {
    pub fn new(id: ElementId, title: impl Into<String>) -> Self {
        Self {
            id,
            title: title.into(),
            rows: Vec::new(),
            background: Background::Classic,
        }
    }

    pub fn row(mut self, row: impl IntoElement) -> Self {
        self.rows.push(row.into_any_element());
        self
    }

    /// Headings and row spacing only. Inherits the parent finish.
    pub fn plain(mut self) -> Self {
        self.background = Background::Plain;
        self
    }

    /// Draw a single shallow inset in an existing parent of this material.
    pub fn instrument(mut self, material: SurfaceMaterial) -> Self {
        self.background = Background::Instrument(material);
        self
    }

    /// Own the outer surface. Use the sheet's background, without stacking
    /// its padding, border or entrance animation on top of this group.
    pub fn sheet(mut self, sheet: GlassSheet) -> Self {
        self.background = Background::Sheet(sheet);
        self
    }

    pub fn into_element(self, palette: ControlPalette, metrics: ControlMetrics) -> Stateful<Div> {
        let classic = matches!(self.background, Background::Classic);
        let mut root = div()
            .id(self.id)
            .role(Role::Group)
            .aria_label(self.title.clone())
            .relative()
            .w_full()
            .flex()
            .flex_col()
            .p(px(13.0))
            .gap(px(9.0))
            .text_color(rgb(palette.text));
        root = match self.background {
            Background::Classic => root
                .rounded(px(RadiusScale::TILE))
                .bg(rgba(palette.glass().plate_sub_tint))
                .border_1()
                .border_color(rgba(palette.elevation().hairline)),
            Background::Plain => root,
            Background::Instrument(material) => {
                root.child(instrument_panel(palette, RadiusScale::TILE, material))
            }
            Background::Sheet(sheet) => root.child(sheet.background(palette)),
        };
        if !self.title.is_empty() {
            root = root.child(
                div()
                    .id("heading")
                    .role(Role::Heading)
                    .aria_level(2)
                    .text_size(px(metrics.body_size))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.title),
            );
        }
        for (index, row) in self.rows.into_iter().enumerate() {
            if classic && index > 0 {
                root = root.child(
                    div()
                        .h(px(1.0))
                        .w_full()
                        .bg(rgba(palette.elevation().hairline)),
                );
            }
            root = root.child(row);
        }
        root
    }
}

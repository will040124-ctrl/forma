use forma_theme::{ControlMetrics, ControlPalette, RadiusScale};
use gpui::{
    AnyElement, Div, ElementId, FontWeight, Role, Stateful, div, prelude::*, px, rgb, rgba,
};

pub struct SectionCard {
    id: ElementId,
    title: String,
    rows: Vec<AnyElement>,
}

impl SectionCard {
    pub fn new(id: ElementId, title: impl Into<String>) -> Self {
        Self {
            id,
            title: title.into(),
            rows: Vec::new(),
        }
    }

    pub fn row(mut self, row: impl IntoElement) -> Self {
        self.rows.push(row.into_any_element());
        self
    }

    pub fn into_element(self, palette: ControlPalette, metrics: ControlMetrics) -> Stateful<Div> {
        let elevation = palette.elevation();
        let mut root = div()
            .id(self.id)
            .role(Role::Group)
            .aria_label(self.title.clone())
            .w_full()
            .flex()
            .flex_col()
            .p(px(13.0))
            .gap(px(9.0))
            .rounded(px(RadiusScale::TILE))
            .bg(rgba(palette.glass().plate_sub_tint))
            .border_1()
            .border_color(rgba(elevation.hairline))
            .text_color(rgb(palette.text));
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
            if index > 0 {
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

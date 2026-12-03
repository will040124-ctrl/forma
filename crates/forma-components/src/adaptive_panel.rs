use forma_layout::adaptive_is_wide;
use gpui::{AnyElement, Div, ElementId, IntoElement, Stateful, div, prelude::*, px};

/// Two-pane layout that becomes stacked below `breakpoint`. The caller passes
/// the real available width, so the decision is testable outside GPUI.
pub struct AdaptivePanel {
    id: ElementId,
    available_width: f32,
    breakpoint: f32,
    side_width: f32,
    gap: f32,
    collapsed: bool,
    main: Option<AnyElement>,
    side: Option<AnyElement>,
}

impl AdaptivePanel {
    pub fn new(id: ElementId, available_width: f32) -> Self {
        Self {
            id,
            available_width: available_width.max(0.0),
            breakpoint: 900.0,
            side_width: 300.0,
            gap: 16.0,
            collapsed: false,
            main: None,
            side: None,
        }
    }

    pub fn breakpoint(mut self, breakpoint: f32) -> Self {
        self.breakpoint = breakpoint.max(1.0);
        self
    }

    pub fn side_width(mut self, side_width: f32) -> Self {
        self.side_width = side_width.max(1.0);
        self
    }

    pub fn gap(mut self, gap: f32) -> Self {
        self.gap = gap.max(0.0);
        self
    }

    pub fn collapsed(mut self, collapsed: bool) -> Self {
        self.collapsed = collapsed;
        self
    }

    pub fn main(mut self, main: impl IntoElement) -> Self {
        self.main = Some(main.into_any_element());
        self
    }

    pub fn side(mut self, side: impl IntoElement) -> Self {
        self.side = Some(side.into_any_element());
        self
    }

    pub fn into_element(self) -> Stateful<Div> {
        let wide = adaptive_is_wide(self.available_width, self.breakpoint);
        let mut root = div().id(self.id).gap(px(self.gap));
        root = if wide {
            root.flex().flex_row().items_start()
        } else {
            root.flex().flex_col()
        };
        if let Some(main) = self.main {
            let wrapper = if wide {
                div().flex_1().min_w(px(0.0))
            } else {
                div().w_full()
            };
            root = root.child(wrapper.child(main));
        }
        if let Some(side) = self.side {
            if !self.collapsed {
                let wrapper = if wide {
                    div().w(px(self.side_width)).flex_none()
                } else {
                    div().w_full()
                };
                root = root.child(wrapper.child(side));
            }
        }
        root
    }
}
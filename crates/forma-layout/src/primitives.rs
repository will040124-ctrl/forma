//! Layout primitives independent of GPUI: alignment, wrapping flow, grid
//! placement, size constraints and viewport culling.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayoutRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl LayoutRect {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn right(&self) -> f32 {
        self.x + self.width
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.height
    }

    pub fn translated(self, dx: f32, dy: f32) -> Self {
        Self::new(self.x + dx, self.y + dy, self.width, self.height)
    }

    pub fn intersects(&self, other: &Self) -> bool {
        self.x < other.right()
            && self.right() > other.x
            && self.y < other.bottom()
            && self.bottom() > other.y
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StackAlign {
    Start,
    Center,
    End,
    Stretch,
}

fn aligned(container: f32, child: f32, align: StackAlign) -> (f32, f32) {
    match align {
        StackAlign::Start => (0.0, child),
        StackAlign::Center => ((container - child) * 0.5, child),
        StackAlign::End => (container - child, child),
        StackAlign::Stretch => (0.0, container),
    }
}

pub fn stack_child(
    container: LayoutRect,
    child_width: f32,
    child_height: f32,
    horizontal: StackAlign,
    vertical: StackAlign,
) -> LayoutRect {
    let (x, width) = aligned(container.width, child_width, horizontal);
    let (y, height) = aligned(container.height, child_height, vertical);
    LayoutRect::new(container.x + x, container.y + y, width, height)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlowLayout {
    pub max_width: f32,
    pub gap_x: f32,
    pub gap_y: f32,
}

impl FlowLayout {
    pub fn new(max_width: f32, gap_x: f32, gap_y: f32) -> Self {
        Self {
            max_width: max_width.max(1.0),
            gap_x: gap_x.max(0.0),
            gap_y: gap_y.max(0.0),
        }
    }

    /// Places items left-to-right, wrapping when the next item would exceed the
    /// row. Returns rects plus the total content height.
    pub fn arrange(&self, items: &[(f32, f32)]) -> (Vec<LayoutRect>, f32) {
        let mut rects = Vec::with_capacity(items.len());
        let mut x = 0.0;
        let mut y = 0.0;
        let mut row_height = 0.0f32;
        for &(width, height) in items {
            let width = width.max(0.0);
            let height = height.max(0.0);
            if x > 0.0 && x + width > self.max_width {
                x = 0.0;
                y += row_height + self.gap_y;
                row_height = 0.0;
            }
            rects.push(LayoutRect::new(x, y, width, height));
            x += width + self.gap_x;
            row_height = row_height.max(height);
        }
        (rects, y + row_height)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridLayout {
    pub columns: usize,
    pub cell_width: f32,
    pub cell_height: f32,
    pub gap_x: f32,
    pub gap_y: f32,
}

impl GridLayout {
    pub fn new(columns: usize, cell_width: f32, cell_height: f32, gap: f32) -> Self {
        Self {
            columns: columns.max(1),
            cell_width: cell_width.max(0.0),
            cell_height: cell_height.max(0.0),
            gap_x: gap.max(0.0),
            gap_y: gap.max(0.0),
        }
    }

    pub fn arrange(&self, count: usize) -> Vec<LayoutRect> {
        (0..count)
            .map(|index| {
                let col = index % self.columns;
                let row = index / self.columns;
                LayoutRect::new(
                    col as f32 * (self.cell_width + self.gap_x),
                    row as f32 * (self.cell_height + self.gap_y),
                    self.cell_width,
                    self.cell_height,
                )
            })
            .collect()
    }

    pub fn height(&self, count: usize) -> f32 {
        if count == 0 {
            return 0.0;
        }
        let rows = count.div_ceil(self.columns);
        rows as f32 * self.cell_height + (rows.saturating_sub(1)) as f32 * self.gap_y
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Constraint {
    pub min_width: Option<f32>,
    pub max_width: Option<f32>,
    pub min_height: Option<f32>,
    pub max_height: Option<f32>,
}

impl Constraint {
    pub const NONE: Self = Self {
        min_width: None,
        max_width: None,
        min_height: None,
        max_height: None,
    };

    pub fn min_width(mut self, value: f32) -> Self {
        self.min_width = Some(value.max(0.0));
        self
    }

    pub fn max_width(mut self, value: f32) -> Self {
        self.max_width = Some(value.max(0.0));
        self
    }

    pub fn min_height(mut self, value: f32) -> Self {
        self.min_height = Some(value.max(0.0));
        self
    }

    pub fn max_height(mut self, value: f32) -> Self {
        self.max_height = Some(value.max(0.0));
        self
    }

    pub fn clamp(&self, width: f32, height: f32) -> (f32, f32) {
        let mut width = width.max(0.0);
        let mut height = height.max(0.0);
        if let Some(min) = self.min_width {
            width = width.max(min);
        }
        if let Some(max) = self.max_width {
            width = width.min(max);
        }
        if let Some(min) = self.min_height {
            height = height.max(min);
        }
        if let Some(max) = self.max_height {
            height = height.min(max);
        }
        (width, height)
    }
}

/// Whether a two-pane layout should stay side-by-side at this width.
pub fn adaptive_is_wide(available_width: f32, breakpoint: f32) -> bool {
    available_width.is_finite()
        && breakpoint.is_finite()
        && available_width >= breakpoint
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    pub width: f32,
    pub height: f32,
    pub offset_x: f32,
    pub offset_y: f32,
}

impl Viewport {
    pub fn new(width: f32, height: f32) -> Self {
        Self {
            width: width.max(1.0),
            height: height.max(1.0),
            offset_x: 0.0,
            offset_y: 0.0,
        }
    }

    pub fn with_offset(mut self, offset_x: f32, offset_y: f32) -> Self {
        self.offset_x = offset_x;
        self.offset_y = offset_y;
        self
    }

    pub fn bounds(&self) -> LayoutRect {
        LayoutRect::new(0.0, 0.0, self.width, self.height)
    }

    pub fn to_screen(&self, rect: LayoutRect) -> LayoutRect {
        rect.translated(-self.offset_x, -self.offset_y)
    }

    pub fn visible(&self, rect: LayoutRect) -> bool {
        self.to_screen(rect).intersects(&self.bounds())
    }

    pub fn clamp_offset(&self, content_width: f32, content_height: f32) -> (f32, f32) {
        let max_x = (content_width - self.width).max(0.0);
        let max_y = (content_height - self.height).max(0.0);
        (self.offset_x.clamp(0.0, max_x), self.offset_y.clamp(0.0, max_y))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stack_alignment_respects_edges_and_stretch() {
        let container = LayoutRect::new(10.0, 20.0, 200.0, 100.0);
        let centered = stack_child(
            container,
            50.0,
            40.0,
            StackAlign::Center,
            StackAlign::Center,
        );
        assert_eq!(centered, LayoutRect::new(85.0, 50.0, 50.0, 40.0));
        let stretched = stack_child(
            container,
            50.0,
            40.0,
            StackAlign::Stretch,
            StackAlign::End,
        );
        assert_eq!(stretched, LayoutRect::new(10.0, 80.0, 200.0, 40.0));
    }

    #[test]
    fn flow_wraps_and_reports_height() {
        let flow = FlowLayout::new(100.0, 10.0, 5.0);
        let (rects, height) = flow.arrange(&[(40.0, 20.0), (40.0, 30.0), (40.0, 10.0)]);
        assert_eq!(rects[0], LayoutRect::new(0.0, 0.0, 40.0, 20.0));
        assert_eq!(rects[1], LayoutRect::new(50.0, 0.0, 40.0, 30.0));
        assert_eq!(rects[2], LayoutRect::new(0.0, 35.0, 40.0, 10.0));
        assert_eq!(height, 45.0);
    }

    #[test]
    fn grid_places_cells_in_rows() {
        let grid = GridLayout::new(3, 50.0, 40.0, 8.0);
        let rects = grid.arrange(4);
        assert_eq!(rects[2], LayoutRect::new(116.0, 0.0, 50.0, 40.0));
        assert_eq!(rects[3], LayoutRect::new(0.0, 48.0, 50.0, 40.0));
        assert_eq!(grid.height(4), 88.0);
    }

    #[test]
    fn constraints_clamp_both_axes() {
        let c = Constraint::NONE.min_width(40.0).max_width(80.0).min_height(20.0);
        assert_eq!(c.clamp(10.0, 5.0), (40.0, 20.0));
        assert_eq!(c.clamp(200.0, 50.0), (80.0, 50.0));
    }

    #[test]
    fn adaptive_breakpoint_handles_invalid_values() {
        assert!(adaptive_is_wide(900.0, 900.0));
        assert!(!adaptive_is_wide(899.9, 900.0));
        assert!(!adaptive_is_wide(f32::NAN, 900.0));
        assert!(!adaptive_is_wide(1000.0, f32::INFINITY));
    }

    #[test]
    fn viewport_culls_and_clamps() {
        let viewport = Viewport::new(100.0, 80.0).with_offset(40.0, 10.0);
        assert!(viewport.visible(LayoutRect::new(40.0, 10.0, 20.0, 20.0)));
        assert!(!viewport.visible(LayoutRect::new(150.0, 0.0, 20.0, 20.0)));
        assert_eq!(viewport.clamp_offset(240.0, 400.0), (40.0, 10.0));
    }
}
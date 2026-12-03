use forma_layout::{Constraint, StackAlign};
use gpui::{AnyElement, Div, ElementId, IntoElement, Stateful, div, prelude::*, px};

fn align_horizontal(layer: Div, align: StackAlign) -> Div {
    match align {
        StackAlign::Start => layer.justify_start(),
        StackAlign::Center => layer.justify_center(),
        StackAlign::End => layer.justify_end(),
        StackAlign::Stretch => layer,
    }
}

fn align_vertical(layer: Div, align: StackAlign) -> Div {
    match align {
        StackAlign::Start => layer.items_start(),
        StackAlign::Center => layer.items_center(),
        StackAlign::End => layer.items_end(),
        StackAlign::Stretch => layer.items_stretch(),
    }
}

/// Overlay layers inside a fixed box. Each child occupies the whole box and is
/// aligned by the stack; later children paint above earlier ones.
pub struct Stack {
    id: ElementId,
    width: f32,
    height: f32,
    horizontal: StackAlign,
    vertical: StackAlign,
    children: Vec<AnyElement>,
}

impl Stack {
    pub fn new(id: ElementId, width: f32, height: f32) -> Self {
        Self {
            id,
            width: width.max(1.0),
            height: height.max(1.0),
            horizontal: StackAlign::Stretch,
            vertical: StackAlign::Stretch,
            children: Vec::new(),
        }
    }

    pub fn align(mut self, horizontal: StackAlign, vertical: StackAlign) -> Self {
        self.horizontal = horizontal;
        self.vertical = vertical;
        self
    }

    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.children.push(child.into_any_element());
        self
    }

    pub fn into_element(self) -> Stateful<Div> {
        let mut root = div().id(self.id).relative().w(px(self.width)).h(px(self.height));
        for child in self.children {
            let layer = div()
                .absolute()
                .top(px(0.0))
                .left(px(0.0))
                .size_full()
                .flex();
            let layer = align_horizontal(align_vertical(layer, self.vertical), self.horizontal);
            let layer = if self.horizontal == StackAlign::Stretch || self.vertical == StackAlign::Stretch {
                layer.child(div().size_full().child(child))
            } else {
                layer.child(child)
            };
            root = root.child(layer);
        }
        root
    }
}

/// Wrapping horizontal flow. Children keep their natural width; rows wrap at
/// `width`, with uniform gap on both axes.
pub struct Flow {
    id: ElementId,
    width: f32,
    gap: f32,
    children: Vec<AnyElement>,
}

impl Flow {
    pub fn new(id: ElementId, width: f32, gap: f32) -> Self {
        Self {
            id,
            width: width.max(1.0),
            gap: gap.max(0.0),
            children: Vec::new(),
        }
    }

    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.children.push(child.into_any_element());
        self
    }

    pub fn into_element(self) -> Stateful<Div> {
        let mut row = div()
            .id(self.id)
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(self.gap))
            .w(px(self.width));
        for child in self.children {
            row = row.child(child);
        }
        row
    }
}

/// Fixed-cell grid. Cells are exactly `cell_width` wide and `cell_height` tall,
/// wrapping after `width` would be exceeded.
pub struct Grid {
    id: ElementId,
    width: f32,
    cell_width: f32,
    cell_height: f32,
    gap: f32,
    children: Vec<AnyElement>,
}

impl Grid {
    pub fn new(id: ElementId, width: f32, cell_width: f32, cell_height: f32, gap: f32) -> Self {
        Self {
            id,
            width: width.max(1.0),
            cell_width: cell_width.max(1.0),
            cell_height: cell_height.max(1.0),
            gap: gap.max(0.0),
            children: Vec::new(),
        }
    }

    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.children.push(child.into_any_element());
        self
    }

    pub fn into_element(self) -> Stateful<Div> {
        let mut row = div()
            .id(self.id)
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(self.gap))
            .w(px(self.width));
        for child in self.children {
            row = row.child(
                div()
                    .w(px(self.cell_width))
                    .h(px(self.cell_height))
                    .child(child),
            );
        }
        row
    }
}

/// Applies a size constraint to a single child.
pub struct ConstraintBox {
    id: ElementId,
    constraint: Constraint,
    child: Option<AnyElement>,
}

impl ConstraintBox {
    pub fn new(id: ElementId) -> Self {
        Self {
            id,
            constraint: Constraint::NONE,
            child: None,
        }
    }

    pub fn constraint(mut self, constraint: Constraint) -> Self {
        self.constraint = constraint;
        self
    }

    pub fn min_width(mut self, value: f32) -> Self {
        self.constraint = self.constraint.min_width(value);
        self
    }

    pub fn max_width(mut self, value: f32) -> Self {
        self.constraint = self.constraint.max_width(value);
        self
    }

    pub fn min_height(mut self, value: f32) -> Self {
        self.constraint = self.constraint.min_height(value);
        self
    }

    pub fn max_height(mut self, value: f32) -> Self {
        self.constraint = self.constraint.max_height(value);
        self
    }

    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.child = Some(child.into_any_element());
        self
    }

    pub fn into_element(self) -> Stateful<Div> {
        let mut root = div().id(self.id);
        if let Some(value) = self.constraint.min_width {
            root = root.min_w(px(value));
        }
        if let Some(value) = self.constraint.max_width {
            root = root.max_w(px(value));
        }
        if let Some(value) = self.constraint.min_height {
            root = root.min_h(px(value));
        }
        if let Some(value) = self.constraint.max_height {
            root = root.max_h(px(value));
        }
        if let Some(child) = self.child {
            root = root.child(child);
        }
        root
    }
}

/// Clipping viewport with caller-owned 2D offset. No scrollbar; pair it with
/// `ScrollArea` when the caller wants a thumb.
pub struct ViewportBox {
    id: ElementId,
    width: f32,
    height: f32,
    offset_x: f32,
    offset_y: f32,
    children: Vec<AnyElement>,
}

impl ViewportBox {
    pub fn new(id: ElementId, width: f32, height: f32) -> Self {
        Self {
            id,
            width: width.max(1.0),
            height: height.max(1.0),
            offset_x: 0.0,
            offset_y: 0.0,
            children: Vec::new(),
        }
    }

    pub fn offset(mut self, x: f32, y: f32) -> Self {
        self.offset_x = x;
        self.offset_y = y;
        self
    }

    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.children.push(child.into_any_element());
        self
    }

    pub fn into_element(self) -> Stateful<Div> {
        let mut content = div()
            .absolute()
            .left(px(-self.offset_x))
            .top(px(-self.offset_y))
            .flex()
            .flex_col();
        for child in self.children {
            content = content.child(child);
        }
        div()
            .id(self.id)
            .relative()
            .w(px(self.width))
            .h(px(self.height))
            .overflow_hidden()
            .child(content)
    }
}
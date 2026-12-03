//! Empty and loading placeholders. Both are static by design: `docs/design-usage.md`
//! §9 requires an empty state to explain why it is empty and what to do next, and
//! forbids looping breathing animations for loading.

use forma_theme::{ControlMetrics, ControlPalette, tokens};
use gpui::{AnyElement, DefiniteLength, Div, ElementId, Length, Role, Stateful, div, prelude::*, px, rgb};

fn fraction(value: f32) -> Length {
    Length::Definite(DefiniteLength::Fraction(value.clamp(0.0, 1.0)))
}

/// Explains an empty region and offers the next step. A bare "暂无数据" is not
/// enough: `reason` says why, and `action` gives the way out.
pub struct EmptyState {
    id: ElementId,
    title: String,
    reason: String,
    action: Option<AnyElement>,
}

impl EmptyState {
    pub fn new(id: ElementId, title: impl Into<String>, reason: impl Into<String>) -> Self {
        Self {
            id,
            title: title.into(),
            reason: reason.into(),
            action: None,
        }
    }

    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.action = Some(action.into_any_element());
        self
    }

    pub fn into_element(self, palette: ControlPalette, metrics: ControlMetrics) -> Stateful<Div> {
        let mut root = div()
            .id(self.id)
            .w_full()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .p(px(24.0))
            .rounded(px(metrics.card_radius))
            .bg(rgb(palette.surface))
            .role(Role::Group)
            .aria_label(self.title.clone())
            .child(
                div()
                    .text_size(px(metrics.title_size))
                    .text_color(rgb(palette.text))
                    .child(self.title),
            )
            .child(
                div()
                    .text_size(px(metrics.body_size))
                    .text_color(rgb(palette.text_muted))
                    .child(self.reason),
            );

        if let Some(action) = self.action {
            root = root.child(div().pt(px(4.0)).child(action));
        }
        root
    }
}

/// A static placeholder surface. No shimmer and no breathing: the shape tells the
/// user content is coming without animating for its own sake.
pub struct Skeleton {
    width: Length,
    height: f32,
    radius: f32,
}

impl Skeleton {
    /// A text-line placeholder at body height, filling the parent width.
    pub fn line() -> Self {
        Self {
            width: Length::Definite(DefiniteLength::Fraction(1.0)),
            height: 13.0,
            radius: tokens::radius::SMALL,
        }
    }

    /// A block placeholder for cover art, cards or media.
    pub fn block(width: f32, height: f32) -> Self {
        Self {
            width: px(width.max(1.0)).into(),
            height: height.max(1.0),
            radius: tokens::radius::LARGE,
        }
    }

    /// Fixed pixel width instead of filling.
    pub fn width(mut self, width: f32) -> Self {
        self.width = px(width.max(1.0)).into();
        self
    }

    /// Fraction of the parent width, for varied line lengths.
    pub fn fraction(mut self, value: f32) -> Self {
        self.width = fraction(value);
        self
    }

    pub fn height(mut self, height: f32) -> Self {
        self.height = height.max(1.0);
        self
    }

    pub fn radius(mut self, radius: f32) -> Self {
        self.radius = radius.max(0.0);
        self
    }

    pub fn into_element(self, palette: ControlPalette) -> Div {
        div()
            .w(self.width)
            .h(px(self.height))
            .rounded(px(self.radius))
            .bg(rgb(palette.surface_hover))
    }

    /// A static multi-line group. The last line is shorter so the block reads as
    /// text rather than a solid slab; lengths are fixed, never animated.
    pub fn lines(count: usize, gap: f32, palette: ControlPalette) -> Div {
        let count = count.max(1);
        let mut column = div().w_full().flex().flex_col().gap(px(gap.max(0.0)));
        for index in 0..count {
            let line = if index + 1 == count && count > 1 {
                Skeleton::line().fraction(0.6)
            } else {
                Skeleton::line()
            };
            column = column.child(line.into_element(palette));
        }
        column
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_state_keeps_both_the_reason_and_the_action() {
        let state = EmptyState::new(ElementId::Name("t:empty".into()), "曲库为空", "还没有添加本地文件夹")
            .action(div().child("添加文件夹"));
        assert_eq!(state.title, "曲库为空");
        assert!(!state.reason.is_empty());
        assert!(state.action.is_some());
    }

    #[test]
    fn empty_state_without_an_action_is_still_valid() {
        let state = EmptyState::new(ElementId::Name("t:none".into()), "没有匹配", "换个关键词试试");
        assert!(state.action.is_none());
    }

    #[test]
    fn skeleton_line_fills_and_block_is_fixed() {
        assert!(matches!(
            Skeleton::line().width,
            Length::Definite(DefiniteLength::Fraction(v)) if (v - 1.0).abs() < 1e-6
        ));
        let block = Skeleton::block(120.0, 120.0);
        assert_eq!(block.height, 120.0);
        assert!(matches!(block.width, Length::Definite(DefiniteLength::Absolute(_))));
    }

    #[test]
    fn skeleton_clamps_degenerate_sizes() {
        assert_eq!(Skeleton::block(-5.0, 0.0).height, 1.0);
        assert_eq!(Skeleton::line().height(-1.0).height, 1.0);
        assert_eq!(Skeleton::line().radius(-3.0).radius, 0.0);
        assert!(matches!(
            Skeleton::line().fraction(4.0).width,
            Length::Definite(DefiniteLength::Fraction(v)) if (v - 1.0).abs() < 1e-6
        ));
    }
}
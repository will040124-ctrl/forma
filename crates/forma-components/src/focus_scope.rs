use gpui::{AnyElement, Div, ElementId, FocusHandle, IntoElement, Stateful, div, prelude::*, px};

/// Next member index for Tab / Shift+Tab. `None` starts at the first member.
pub fn cycle_focus(current: Option<usize>, len: usize, reverse: bool) -> Option<usize> {
    if len == 0 {
        return None;
    }
    Some(match (current, reverse) {
        (Some(0), true) => len - 1,
        (Some(index), true) => index.saturating_sub(1).min(len - 1),
        (Some(index), false) => (index + 1) % len,
        (None, _) => 0,
    })
}

/// Keyboard focus scope. Tab / Shift+Tab cycle inside `members` and stop
/// propagation so focus does not escape to the rest of the window.
pub struct FocusScope {
    id: ElementId,
    focus: FocusHandle,
    members: Vec<FocusHandle>,
    width: Option<f32>,
    height: Option<f32>,
    children: Vec<AnyElement>,
}

impl FocusScope {
    pub fn new(id: ElementId, focus: &FocusHandle, members: Vec<FocusHandle>) -> Self {
        Self {
            id,
            focus: focus.clone(),
            members,
            width: None,
            height: None,
            children: Vec::new(),
        }
    }

    pub fn size(mut self, width: f32, height: f32) -> Self {
        self.width = Some(width.max(1.0));
        self.height = Some(height.max(1.0));
        self
    }

    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.children.push(child.into_any_element());
        self
    }

    pub fn into_element(self) -> Stateful<Div> {
        let members = self.members;
        let mut root = div()
            .id(self.id)
            .flex()
            .flex_col()
            .track_focus(&self.focus)
            .on_key_down(move |event, window, cx| {
                if event.keystroke.key.as_str() != "tab" || members.is_empty() {
                    return;
                }
                let shift = event.keystroke.modifiers.shift;
                let current = members.iter().position(|handle| handle.is_focused(window));
                if let Some(next) = cycle_focus(current, members.len(), shift) {
                    members[next].focus(window, cx);
                }
                cx.stop_propagation();
            });
        if let Some(width) = self.width {
            root = root.w(px(width));
        }
        if let Some(height) = self.height {
            root = root.h(px(height));
        }
        for child in self.children {
            root = root.child(child);
        }
        root
    }
}
#[cfg(test)]
mod tests {
    use super::cycle_focus;

    #[test]
    fn tab_cycles_forward_and_backward() {
        assert_eq!(cycle_focus(None, 3, false), Some(0));
        assert_eq!(cycle_focus(Some(0), 3, false), Some(1));
        assert_eq!(cycle_focus(Some(2), 3, false), Some(0));
        assert_eq!(cycle_focus(Some(0), 3, true), Some(2));
        assert_eq!(cycle_focus(Some(1), 3, true), Some(0));
        assert_eq!(cycle_focus(Some(0), 0, false), None);
    }
}

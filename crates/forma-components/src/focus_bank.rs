use std::{cell::RefCell, collections::HashMap};

use gpui::{App, FocusHandle};

/// Allocates one stable [`FocusHandle`] per key.
///
/// Two rendered elements must never share a focus handle: GPUI records one
/// accessibility focus node per frame, and duplicate owners trip its invariant.
/// Keep one bank in the owning app and ask for handles by a stable key.
#[derive(Default)]
pub struct FocusBank {
    handles: RefCell<HashMap<String, FocusHandle>>,
}

impl FocusBank {
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the handle for `key`, creating it on first use.
    pub fn get(&self, key: impl Into<String>, cx: &mut App) -> FocusHandle {
        let key = key.into();
        if let Some(handle) = self.handles.borrow().get(&key) {
            return handle.clone();
        }
        let handle = cx.focus_handle();
        self.handles.borrow_mut().insert(key, handle.clone());
        handle
    }

    /// Drops a handle that belongs to a surface which is gone for good.
    pub fn remove(&self, key: &str) {
        self.handles.borrow_mut().remove(key);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;

    #[gpui::test]
    fn reuses_one_handle_per_key(cx: &mut TestAppContext) {
        let bank = FocusBank::new();
        let first = cx.update(|cx| bank.get("gallery.toggle", cx));
        let again = cx.update(|cx| bank.get("gallery.toggle", cx));
        let other = cx.update(|cx| bank.get("gallery.select", cx));
        assert_eq!(first, again);
        assert_ne!(first, other);

        bank.remove("gallery.toggle");
        let recreated = cx.update(|cx| bank.get("gallery.toggle", cx));
        assert_ne!(first, recreated);
    }
}

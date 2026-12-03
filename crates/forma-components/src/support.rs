use gpui::ElementId;

/// Stable child id derived from a component id. GPUI keeps animation state by
/// element id, so decorative children must not collide across instances.
pub(crate) fn sub_id(id: &ElementId, suffix: &str) -> ElementId {
    ElementId::Name(format!("{id:?}:{suffix}").into())
}
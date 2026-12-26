//! Segmented controls share a single well per visual line. Each switch
//! latches vertically in place, so an interrupted choice never slides
//! over unrelated labels or between wrapped lines.
use std::{cell::Cell, rc::Rc};

use forma_material::{Porcelain, PorcelainShape};
use forma_theme::ControlPalette;
use gpui::{Bounds, Pixels, Window, canvas, prelude::*, px, rgb};

use crate::{
    feedback::{Response, Travel, measured_interaction},
    relief::{Cap, blend, well},
};

type Slots = Rc<[Cell<Bounds<Pixels>>]>;

pub(crate) struct KeyBank {
    slots: Slots,
    keys: forma_gpui::PorcelainKeys,
    palette: ControlPalette,
    reduced: bool,
}

fn same_line(a: Bounds<Pixels>, b: Bounds<Pixels>) -> bool {
    !a.is_empty() && !b.is_empty() && (a.center().y - b.center().y).abs() < px(1.)
}

fn ends(slots: &[Cell<Bounds<Pixels>>], i: usize) -> (bool, bool) {
    let b = slots[i].get();
    (
        i == 0 || !same_line(slots[i - 1].get(), b),
        i + 1 == slots.len() || !same_line(b, slots[i + 1].get()),
    )
}

impl KeyBank {
    pub fn new(len: usize, palette: ControlPalette, reduced: bool) -> Self {
        Self {
            slots: (0..len).map(|_| Cell::default()).collect(),
            keys: forma_gpui::PorcelainKeys::new(len),
            palette,
            reduced,
        }
    }

    pub fn wells(&self) -> impl IntoElement + use<> {
        let slots = self.slots.clone();
        let palette = self.palette;
        canvas(
            |_, _, _| {},
            move |_, _, w, _| {
                if forma_gpui::native_materials_available(w) {
                    return;
                }
                let dark = palette.is_dark();
                let floor = if dark { rgb(0x22211f) } else { rgb(0xc4beb6) };
                let mut row = Bounds::default();
                for (i, slot) in slots.iter().enumerate() {
                    let b = slot.get();
                    if b.is_empty() {
                        continue;
                    }
                    let (first, last) = ends(&slots, i);
                    row = if first { b } else { row.union(&b) };
                    if last {
                        well(row, 10.5, dark, floor, 0.127, w);
                    }
                }
            },
        )
        .absolute()
        .inset_0()
    }

    pub fn face(&self, i: usize, selected: bool, travel: Travel) -> impl IntoElement + use<> {
        self.face_with_ink(i, selected, travel, None)
    }

    pub fn face_with_ink(
        &self,
        i: usize,
        selected: bool,
        travel: Travel,
        ink: Option<crate::ReliefMotion>,
    ) -> impl IntoElement + use<> {
        let measure = self.slots.clone();
        let slots = self.slots.clone();
        let keys = self.keys.clone();
        let palette = self.palette;
        measured_interaction(
            selected,
            self.reduced,
            move |b| measure[i].set(b),
            move |b, state, w| {
                if let Some(ink) = ink {
                    ink.update_pose(state);
                }
                let depth = state.choice_depth;
                if !state.reduced {
                    travel.set(1.63 * depth - 0.28);
                }
                let (first, last) = ends(&slots, i);
                let control = Porcelain::new(
                    PorcelainShape::Segment { first, last },
                    depth,
                    state.hover * (1. - 0.6 * depth),
                    1.,
                );
                if !keys.paint(i, w, b, !palette.is_dark(), control) {
                    paint_key(b, (first, last), palette, state, depth, w);
                }
            },
        )
    }
}

fn paint_key(
    mut b: Bounds<Pixels>,
    (first, last): (bool, bool),
    p: ControlPalette,
    state: Response,
    depth: f32,
    w: &mut Window,
) {
    let mut cap = Cap::neutral(p);
    let latch = state.selection;
    let left = if first { 0.88 } else { 0.34 };
    let right = if last { 0.88 } else { 0.34 };
    b.size.width -= px(left + right);
    b.origin.x += px(left);
    b.size.height -= px(2.1);
    b.origin.y += px(0.28 + 1.63 * depth);
    // The porcelain itself stays neutral. A seated key gets less window
    // light, while graphite legends get darker to preserve contrast.
    let shade = if p.is_dark() {
        rgb(0x070605)
    } else {
        rgb(0x6e6152)
    };
    cap.base = blend(
        cap.base,
        shade,
        if p.is_dark() { 0.30 } else { 0.059 } * latch,
    );
    cap.pressure = depth;
    cap.hover = state.hover * (1. - 0.6 * latch);
    w.with_unsnapped_paint(|w| cap.joined(b, first, last, w));
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{point, size};

    #[test]
    fn only_exposed_ends_are_rounded_after_wrapping() {
        let slot = |x, y| Cell::new(Bounds::new(point(px(x), px(y)), size(px(56.), px(32.))));
        let slots = [slot(0., 0.), slot(56., 0.), slot(112., 0.), slot(112., 34.)];
        assert_eq!(ends(&slots, 0), (true, false));
        assert_eq!(ends(&slots, 1), (false, false));
        assert_eq!(ends(&slots, 2), (false, true));
        assert_eq!(ends(&slots, 3), (true, true));
    }
}

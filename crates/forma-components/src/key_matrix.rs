//! A bank of equal-pitch keys, laid out in explicit rows. The caller
//! supplies the interactive elements so their IDs, focus and keyboard model
//! survive a change of presentation or column count.

use forma_theme::ControlPalette;
use gpui::{
    AnyElement, Div, FontWeight, SharedString, Stateful, div, prelude::*, px, relative, rgb, rgba,
};

use crate::{chip_group::keys::KeyBank, feedback::Travel, relief::blend};

struct Key {
    control: Stateful<Div>,
    selected: bool,
    legend: AnyElement,
    ink: Option<crate::ReliefMotion>,
}

/// Reuses the segmented control's shared seams, light and latched travel.
/// Render into a container with a definite width. All rows share the same
/// pitch, including a partial final row.
pub struct KeyMatrix {
    keys: Vec<Key>,
    columns: usize,
    height: f32,
    centered: bool,
    reduced: bool,
    frameless: bool,
}

impl KeyMatrix {
    /// `height` is the height of one key in logical pixels.
    pub fn new(columns: usize, height: f32) -> Self {
        Self {
            keys: Vec::new(),
            columns: columns.max(1),
            height: if height.is_finite() && height > 0. {
                height
            } else {
                35.
            },
            centered: false,
            reduced: false,
            frameless: false,
        }
    }

    /// Center incomplete rows without stretching their keys.
    pub fn centered_rows(mut self) -> Self {
        self.centered = true;
        self
    }

    pub fn reduced_motion(mut self, reduced: bool) -> Self {
        self.reduced = reduced;
        self
    }

    /// Print the legends on the panel itself. Only a pressed or selected
    /// choice sinks into the panel. Hit targets and keyboard order stay fixed.
    pub fn frameless(mut self, frameless: bool) -> Self {
        self.frameless = frameless;
        self
    }

    /// Supply a stable, labelled control with its own role, focus and events.
    /// The matrix owns sizing, focus border, relief and the printed legend.
    pub fn key(
        self,
        control: Stateful<Div>,
        selected: bool,
        label: impl Into<SharedString>,
    ) -> Self {
        self.key_content(control, selected, Travel::stable_label(label))
    }

    /// A custom legend can include artwork. The whole legend moves with
    /// the cap while hit testing and keyboard focus stay in the opening.
    pub fn key_content(
        mut self,
        control: Stateful<Div>,
        selected: bool,
        legend: impl IntoElement,
    ) -> Self {
        self.keys.push(Key {
            control,
            selected,
            legend: legend.into_any_element(),
            ink: None,
        });
        self
    }

    /// Pass the cap's own pressure to a custom legend. The matrix moves the
    /// content as one piece, so the artwork should apply light only.
    pub fn key_with_relief<E: IntoElement>(
        mut self,
        control: Stateful<Div>,
        selected: bool,
        legend: impl FnOnce(crate::ReliefMotion) -> E,
    ) -> Self {
        let motion = crate::ReliefMotion::default();
        self.keys.push(Key {
            control,
            selected,
            legend: legend(motion.clone()).into_any_element(),
            ink: Some(motion),
        });
        self
    }

    pub fn into_element(self, palette: ControlPalette) -> Div {
        self.into_element_with_rows(palette, |_, row| row)
    }

    /// Wrap each complete row, e.g. to reveal the focused row in a scroll
    /// view. Keep the wrapper full-width and free of horizontal insets.
    pub fn into_element_with_rows(
        self,
        palette: ControlPalette,
        mut wrap: impl FnMut(usize, Div) -> Div,
    ) -> Div {
        let count = self.keys.len();
        let reduced = self.reduced;
        let bank = (!self.frameless).then(|| KeyBank::new(count, palette, reduced));
        let mut matrix = div()
            .relative()
            .w_full()
            .min_w_0()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(3.))
            .when_some(bank.as_ref(), |d, bank| d.child(bank.wells()));
        let mut keys = self.keys.into_iter().enumerate();
        let width = relative(1. / self.columns as f32);
        let size = Travel::key_font_size(self.height);
        for line in 0..count.div_ceil(self.columns) {
            let mut row = div()
                .w_full()
                .min_w_0()
                .flex_none()
                .flex()
                .when(self.centered, |d| d.justify_center());
            for (index, key) in keys.by_ref().take(self.columns) {
                let selected = key.selected;
                let ink = if selected {
                    rgb(palette.text)
                } else if palette.is_dark() {
                    blend(rgb(palette.text_muted), rgb(palette.text), 0.32)
                } else {
                    rgb(palette.text_muted)
                };
                let travel = Travel::default();
                let base = div()
                    .absolute()
                    .left(px(-1.))
                    .right(px(-1.))
                    .top(px(-1.))
                    .bottom(px(-1.));
                let face = if let Some(bank) = &bank {
                    // Extend to the focus border so neighbouring caps meet.
                    base.child(bank.face_with_ink(index, selected, travel.clone(), key.ink))
                } else {
                    let offset = travel.clone();
                    base.child(crate::feedback::interaction(
                        selected,
                        reduced,
                        move |mut bounds, state, window| {
                            if let Some(ink) = key.ink {
                                ink.update_pose(state);
                            }
                            if !state.reduced {
                                offset.set(1.05 * state.choice_depth);
                            }
                            bounds.origin.x += px(2.);
                            bounds.size.width = (bounds.size.width - px(4.)).max(px(0.));
                            let inset = forma_material::SurfaceInset::choice(
                                !palette.is_dark(),
                                state.choice_depth,
                                state.hover,
                            );
                            forma_gpui::paint_surface_inset(window, bounds, 8., inset);
                        },
                    ))
                };
                let control = key
                    .control
                    .relative()
                    .min_w_0()
                    .w(width)
                    .h(px(self.height))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .px(px(4.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(rgba(0))
                    .focus_visible(move |d| d.border_color(rgb(palette.focus_ring)))
                    .cursor_pointer()
                    .text_size(px(size))
                    .line_height(px(18.))
                    .font_weight(if selected && self.frameless {
                        FontWeight::SEMIBOLD
                    } else if selected {
                        FontWeight::MEDIUM
                    } else {
                        FontWeight::NORMAL
                    })
                    .text_color(ink)
                    .child(face)
                    .child(travel.wrap(key.legend));
                row = row.child(control);
            }
            matrix = matrix.child(wrap(line, row));
        }
        matrix
    }
}

#[cfg(test)]
#[gpui::test]
fn svg_legend_follows_the_key_on_press_cancel_and_latch(cx: &mut gpui::TestAppContext) {
    use crate::{Icon, IconSource, ReliefMotion};
    use gpui::{Context, MouseButton, Render, Window, point};
    use std::{cell::RefCell, rc::Rc};

    struct Host {
        palette: ControlPalette,
        motion: Rc<RefCell<ReliefMotion>>,
        latched: bool,
        frameless: bool,
    }
    impl Render for Host {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let p = self.palette;
            let button = div().id("source").on_click(cx.listener(|s, _, _, cx| {
                s.latched = !s.latched;
                cx.notify();
            }));
            let matrix = KeyMatrix::new(1, 36.)
                .frameless(self.frameless)
                .reduced_motion(true)
                .key_with_relief(button, self.latched, |motion| {
                    self.motion.replace(motion.clone());
                    let mask = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M4 4h4v16H4ZM16 4h4v16h-4Z"/></svg>"#;
                    Icon::new(IconSource::svg(mask.as_slice()), 16., p.text)
                        .relief(motion, p)
                        .into_element()
                })
                .into_element(p);
            div().w(px(100.)).child(matrix)
        }
    }

    for (palette, frameless) in [ControlPalette::LIGHT, ControlPalette::DARK]
        .into_iter()
        .flat_map(|p| [(p, false), (p, true)])
    {
        let motion = Rc::new(RefCell::new(ReliefMotion::default()));
        let (_, window) = cx.add_window_view(|_, _| Host {
            palette,
            motion: motion.clone(),
            latched: false,
            frameless,
        });
        let pose = || motion.borrow().pose();
        let hit = point(px(50.), px(18.));
        let away = point(px(150.), px(18.));
        let left = MouseButton::Left;
        window.simulate_mouse_move(hit, None, Default::default());
        assert_eq!(pose().hover, 1.);
        window.simulate_mouse_down(hit, left, Default::default());
        assert_eq!((pose().press, pose().depth), (1., 1.));
        assert!(pose().reduced && pose().offset_y() == 0.);
        window.simulate_mouse_move(away, left, Default::default());
        window.simulate_mouse_up(away, left, Default::default());
        assert_eq!((pose().press, pose().depth, pose().selection), (0., 0., 0.));
        window.simulate_click(hit, Default::default());
        assert_eq!((pose().press, pose().selection), (0., 1.));
        assert_eq!(pose().depth, forma_material::Porcelain::LATCH);
    }
}

#[cfg(test)]
#[gpui::test]
fn key_matrix_has_contiguous_seams_and_centers_the_last_pair(cx: &mut gpui::TestAppContext) {
    use gpui::{Context, MouseButton, Render, Window, point, size};
    use std::{cell::Cell, rc::Rc};

    struct Panel(Rc<Cell<usize>>);
    impl Render for Panel {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let mut keys = KeyMatrix::new(3, 36.).centered_rows().reduced_motion(true);
            for (i, label) in ["Queue", "Collection", "Settings", "Mini", "Menu"]
                .into_iter()
                .enumerate()
            {
                let key =
                    div()
                        .id(("key", i))
                        .tab_index(0)
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.0.set(i);
                            cx.notify();
                        }));
                keys = keys.key(key, self.0.get() == i, label);
            }
            let matrix = keys.into_element_with_rows(ControlPalette::LIGHT, |line, row| {
                row.on_children_prepainted(move |cells, _, _| {
                    assert_eq!(cells.len(), if line == 0 { 3 } else { 2 });
                    assert_eq!(cells[0].left(), px(if line == 0 { 0. } else { 50. }));
                    assert_eq!(cells[0].top(), px(line as f32 * 39.));
                    assert!(cells.iter().all(|b| b.size == size(px(100.), px(36.))));
                    assert!(cells.windows(2).all(|p| p[0].right() == p[1].left()));
                })
            });
            div().w(px(300.)).child(matrix)
        }
    }

    let selected = Rc::new(Cell::new(0));
    let (_, cx) = cx.add_window_view(|_, _| Panel(selected.clone()));
    let away = point(px(20.), px(55.));
    cx.simulate_mouse_down(
        point(px(160.), px(18.)),
        MouseButton::Left,
        Default::default(),
    );
    assert_eq!(selected.get(), 0);
    cx.simulate_mouse_move(away, MouseButton::Left, Default::default());
    cx.simulate_mouse_up(away, MouseButton::Left, Default::default());
    assert_eq!(selected.get(), 0);
    for (x, y, expected) in [
        (101., 18., 1),
        (99., 18., 0),
        (149., 55., 3),
        (151., 55., 4),
    ] {
        cx.simulate_click(point(px(x), px(y)), Default::default());
        assert_eq!(selected.get(), expected);
    }
}

//! Keep the camera, selected tracks and ready paper of each map separate.
//! The two planes always paint in the same order, even during a reversal.
use forma_ui::ControlFeedback as _;
use super::*;
use std::{mem, sync::Arc};

pub(super) struct Layers {
    pub(super) other: Option<Box<Atlas>>,
    /// Absolute online weight, not time since the last click.
    pub(super) mix: MotionValue,
    pub(super) waiting: bool,
    /// Only retained until the replacement paper covers it. Never parks a
    /// third interactive map or keeps a chain of old textures alive.
    pub(super) outgoing: Option<Box<Atlas>>,
    blend: MotionValue,
}

impl Default for Layers {
    fn default() -> Self {
        let spring = crate::hub::navigation::transition;
        Self {
            other: None,
            mix: spring(0.),
            waiting: false,
            outgoing: None,
            blend: spring(1.),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Plane {
    pub opacity: f32,
    pub ink: f32,
    pub shift: f32,
    pub interactive: bool,
}

impl Plane {
    pub const STILL: Self = Self {
        opacity: 1.,
        ink: 1.,
        shift: 0.,
        interactive: true,
    };

    fn at(online: bool, mix: f32) -> Self {
        let visible = if online { mix } else { 1. - mix };
        // Keep the lower sheet opaque. Fading both maps would expose the page
        // behind them and flash the glass at the midpoint.
        Self {
            opacity: if online {
                smooth_progress(mix, 0.035, 0.965)
            } else {
                1.
            },
            ink: smooth_progress(visible, 0.43, 0.93),
            shift: if online { 1. - mix } else { -mix },
            interactive: false,
        }
    }

    pub fn camera(self, mut view: View, w: f32) -> View {
        if self.shift == 0. {
            return view;
        }
        let excursion = (w * 0.026).min(30.) / w.max(1.);
        // Overscan the edge before translating. Orient both layers around the
        // user's actual focus, including a zoomed or panned view.
        view.zoom *= 1. + 2.05 * excursion * self.shift.abs();
        view.center[0] -= self.shift * excursion / view.zoom;
        view
    }
}

impl Atlas {
    pub(super) fn crossing(&self) -> bool {
        self.layers.outgoing.is_some() || self.changing_layer()
    }

    pub(super) fn changing_layer(&self) -> bool {
        self.layers.other.is_some()
            && (self.layers.waiting
                || (self.layers.mix.value() - f32::from(self.cloud.is_some())).abs() > 0.026)
    }

    pub(super) fn finish_blend(&mut self) {
        if let Some(mut old) = self.layers.outgoing.take() {
            old.retire_paper();
            self.retired.append(&mut old.retired);
        }
    }

    pub(super) fn keep_paper(&mut self) {
        if self.sheet.is_none() {
            return;
        }
        if self.changing_layer() || !self.open {
            self.retire_paper();
            return;
        }
        // A new request arriving before the midpoint should continue from
        // the still-dominant paper, not flash the intermediate result.
        if self.layers.outgoing.is_some() && self.layers.blend.value() < 0.5 {
            self.retire_paper();
        } else {
            self.finish_blend();
            let mut old = Box::new(Self {
                sheet: self.sheet.take(),
                names: mem::take(&mut self.names),
                cloud: self.cloud.clone(),
                view: self.view,
                choice: self.choice.clone(),
                #[cfg(windows)]
                gpu: self.gpu.clone(),
                ..Default::default()
            });
            old.filters.index = self.filters.index.clone();
            old.filters.tagged = old.sheet.as_ref().is_some_and(|p| p.tagged);
            self.layers.outgoing = Some(old);
        }
        self.layers.blend.jump_to(0.);
    }

    pub(super) fn retire_paper(&mut self) {
        if let Some(sheet) = self.sheet.take()
            && let Some((image, _)) = &sheet.print
        {
            self.retired.push(image.clone());
        }
    }

    pub(super) fn retire_layers(&mut self) {
        self.finish_blend();
        self.retire_paper();
        if let Some(mut old) = self.layers.other.take() {
            old.finish_blend();
            old.retire_paper();
            self.retired.append(&mut old.retired);
        }
    }

    pub(super) fn switch_layer(&mut self, target: Option<Arc<online::Cloud>>, reduced: bool) {
        let online = target.is_some();
        let dest = f32::from(online);
        // A manual refresh rebinds the online snapshot; saved local track
        // indices must never be interpreted in the refreshed snapshot.
        if self.cloud.is_some() == online {
            if reduced {
                self.retire_paper();
                self.finish_blend();
            } else {
                self.keep_paper();
            }
            self.overview();
            self.catalog = false;
            self.cloud = target;
            self.working = false;
            self.ticket = Rc::new(());
            self.rebuild = true;
            return;
        }
        // If a filter result is still pending, use its predecessor as
        // the departure surface. It must not become the parked result.
        let departure = if self.sheet.is_none() {
            self.layers.outgoing.take()
        } else {
            None
        };
        self.finish_blend();
        let mut layers = mem::take(&mut self.layers);
        let mut next = layers.other.take().unwrap_or_default();
        next.finish_blend();
        self.retired.append(&mut next.retired);
        if online && !matches!((&next.cloud, &target), (Some(a), Some(b)) if Arc::ptr_eq(a, b)) {
            next.retire_paper();
            self.retired.append(&mut next.retired);
            *next = Atlas::default();
        }
        // Only this generation owns the background worker. A quick switch
        // back will reuse a finished sheet or request a new one, never accept
        // an old worker's results for the wrong track IDs.
        self.ticket = Rc::new(());
        self.working = false;
        self.drag = None;
        self.flight = None;
        self.hover = None;
        self.over = None;
        self.pack = None;
        self.catalog = false;
        self.tagging = None;
        self.naming = None;
        self.search.clear();
        self.recommendations = None;
        self.selection_only = false;
        self.select_box = false;
        next.open = self.open;
        next.cloud = target;
        next.tag_revision = self.tag_revision;
        next.tags = mem::take(&mut self.tags);
        next.retired.append(&mut self.retired);
        next.motion.page = self.motion.page;
        next.motion.drawer = self.motion.drawer;
        next.motion.ink = self.motion.ink;
        #[cfg(windows)]
        {
            next.software = self.software;
            next.gpu = self.gpu.clone();
        }
        let ready = next.sheet.is_some();
        let old_visible = self.sheet.is_some() || departure.is_some();
        if reduced || !old_visible {
            layers.mix.jump_to(dest);
        }
        layers.waiting = !ready && old_visible && !reduced;
        mem::swap(self, &mut next);
        next.layers.outgoing = departure;
        layers.other = Some(next);
        self.layers = layers;
    }
}

impl Layers {
    pub(super) fn tick(&mut self, online: bool, ready: bool, dt: f32, reduced: bool) -> bool {
        let dest = f32::from(online);
        let mut active = false;
        self.mix.set_reduced(reduced);
        if ready || reduced {
            self.waiting = false;
        }
        if !self.waiting {
            self.mix.retarget(dest);
            active |= self.mix.step(dt * 0.82);
        }
        if self.outgoing.is_some() && (ready || reduced) {
            self.blend.set_reduced(reduced);
            self.blend.retarget(1.);
            active |= self.blend.step(dt * 1.17);
        }
        active
    }

    pub(super) fn blend_complete(&self) -> bool {
        self.outgoing.is_some() && self.blend.value() >= 0.973
    }
}

impl AppState {
    pub(super) fn atlas_chart(&self, dims: Pt, cx: &mut Context<Self>) -> AnyElement {
        let a = &self.atlas;
        if self.reduced || !a.crossing() {
            return self.chart_layer(a, dims, Plane::STILL, cx);
        }
        let (lower, upper, mix, glide) = if let Some(previous) = a.layers.outgoing.as_deref() {
            (previous, a, a.layers.blend.value(), 0.24)
        } else if let Some(other) = a.layers.other.as_deref() {
            let other = other.layers.outgoing.as_deref().unwrap_or(other);
            let (local, online) = if a.cloud.is_some() {
                (other, a)
            } else {
                (a, other)
            };
            (local, online, a.layers.mix.value(), 1.)
        } else {
            return self.chart_layer(a, dims, Plane::STILL, cx);
        };
        let mix = mix.clamp(0., 1.);
        let [w, h] = dims;
        let mut root = div()
            .relative()
            .flex_none()
            .w(px(w))
            .h(px(h))
            .overflow_hidden();
        for (layer, above) in [(lower, false), (upper, true)] {
            let mut plane = Plane::at(above, mix);
            plane.shift *= glide;
            if plane.opacity < 0.001 || (!above && mix > 0.966) {
                continue;
            }
            let chart = self.chart_layer(layer, dims, plane, cx);
            root = root.child(
                div()
                    .id(if above { "atlas:upper" } else { "atlas:lower" })
                    .absolute()
                    .inset_0()
                    .opacity(plane.opacity)
                    .child(chart),
            );
        }
        root.child(div().absolute().inset_0().occlude())
            .into_any_element()
    }
}

impl AppState {
    pub(super) fn layer_selector(&self, compact: bool, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette();
        let online = self.atlas.cloud.is_some();
        let wide = crate::i18n::wide();
        let width = match (compact, wide) {
            (true, false) => 64.,
            (false, false) => 72.,
            (true, true) => 84.,
            (false, true) => 90.,
        };
        let track = div()
            .id("atlas:layers")
            .relative()
            .flex_none()
            .flex()
            .items_center()
            .w(px(width * 2. + 4.))
            .h(px(30.))
            .px(px(2.));
        let mut tab = |remote, label: &'static str| {
            let selected = remote == online;
            let id = if remote { "atlas:online" } else { "atlas:local" };
            let focus = self.focus.get(id, cx).tab_stop(true);
            let motion = ReliefMotion::default();
            let ink = if selected { p.text } else { p.text_muted };
            // The check keeps its space when unselected. Switching maps never
            // changes the label's alignment or the pointer target.
            let tick = motion.clone();
            let legend = div()
                .flex()
                .items_center()
                .gap(px(3.))
                .child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, (), window, _| {
                            let alpha = tick.pose().selection;
                            if alpha > 0.001 {
                                Icon::builtin(IconKind::Check, 12., p.text)
                                    .alpha(alpha)
                                    .relief(tick, p)
                                    .paint_vector(bounds.origin, window);
                            }
                        },
                    )
                    .size(px(12.))
                    .flex_none(),
                )
                .child(motion.lettering(label, ink, p));
            div()
                .id(id)
                .track_focus(&focus)
                .role(gpui::Role::Button)
                .aria_label(label)
                .aria_toggled(if selected {
                    gpui::Toggled::True
                } else {
                    gpui::Toggled::False
                })
                .tab_index(0)
                .cursor_pointer()
                .w(px(width))
                .h(px(28.))
                .flex_none()
                .relative()
                .rounded(px(8.))
                .flex()
                .justify_center()
                .items_center()
                .font_weight(if selected {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                })
                .text_size(px(12.5))
                .text_color(rgb(ink))
                .border_1()
                .border_color(rgba(0))
                .focus_visible(move |d| d.border_color(rgb(p.focus_ring)))
                .relief_feedback_with_focus(
                    p,
                    selected,
                    self.reduced,
                    ReliefKind::Inscription,
                    motion.clone(),
                    &focus,
                )
                .child(motion.wrap(legend))
                .on_mouse_down(MouseButton::Left, move |_, w, cx| focus.focus(w, cx))
                .on_click(cx.listener(move |s, _, _, cx| {
                    cx.stop_propagation();
                    if s.atlas.cloud.is_some() != remote {
                        s.switch_atlas_layer(remote, cx);
                    }
                }))
        };
        track
            .child(tab(false, t("本地图", "Local")))
            .child(tab(true, t("在线图", "Online")))
            .into_any_element()
    }
}

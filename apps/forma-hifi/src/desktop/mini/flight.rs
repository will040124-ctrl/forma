//! Compact mode keeps the main HWND and its playback owner. During the
//! transition and in compact mode the GPU surface keeps the same origin.
use super::*;
use crate::{win_shell::MainFrame, window_chrome};
use std::sync::Arc;

pub(in crate::desktop) struct Mode {
    pub(in crate::desktop) view: gpui::Entity<Mini>,
    frame: MainFrame,
    player: gpui::EntityId,
    focus: Option<FocusHandle>,
    transition_focus: FocusHandle,
    still: Option<Arc<gpui::RenderImage>>,
    target: [f32; 2],
    pub(super) phase: f32,
    pub(super) last: Option<Instant>,
    compact: bool,
    popup: bool,
    displacement: [i32; 2],
    returning: bool,
}

fn landing([width, height]: [f32; 2]) -> [f32; 2] {
    [(width - W - 20.).max(0.), (height - H - 20.).max(0.)]
}

fn ease(t: f32) -> f32 {
    let p = t.clamp(0., 1.);
    p * p * (3. - 2. * p)
}

fn pose([width, height]: [f32; 2], [x, y]: [f32; 2], t: f32) -> [f32; 4] {
    let k = ease(t);
    // Preserve the workspace aspect ratio while the text is readable.
    let w = width + (W - width) * k;
    let base = height + (H - height) * k;
    let proportional = height * w / width.max(1.);
    let h = (base + (proportional - base) * (1. - ease((t - 0.44) / 0.42))).clamp(H, height.max(H));
    [x * k, (y * k + base - h).max(0.), w, h]
}

// DirectX readback contains premultiplied colors. GPUI sprites apply alpha
// when painted, so undo the first multiplication on translucent desktops.
fn straight_alpha(pixels: &mut [u8]) {
    for pixel in pixels.chunks_exact_mut(4) {
        let a = u32::from(pixel[3]);
        if a != 0 && a != 255 {
            for channel in &mut pixel[..3] {
                *channel = ((u32::from(*channel) * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
}

// Source-over is not a linear crossfade: fading both layers simultaneously
// lets the desktop show through at the midpoint. Settle the glass underneath
// the outgoing picture first. Both directions use the same absolute phase.
fn layer_opacities(phase: f32) -> (f32, f32) {
    let glass = ease((phase - 0.12) / 0.22);
    let picture = 1. - ease((phase - 0.34) / 0.35);
    (glass, picture)
}

pub(crate) fn restore_main(cx: &mut App) -> bool {
    if !mini_open(cx) {
        return false;
    }
    let m = cx.global_mut::<Desktop>().mini.as_mut().unwrap();
    if !m.returning {
        m.returning = true;
        m.last = Some(Instant::now());
    }
    let id = m.player;
    cx.notify(id);
    true
}

pub(crate) fn toggle_mini(window: &Window, cx: &mut Context<AppState>) {
    if !mini_available(cx) {
        return;
    }
    if let Some(m) = cx.global_mut::<Desktop>().mini.as_mut() {
        m.returning = !m.returning;
        m.last = Some(Instant::now());
        cx.notify();
        return;
    }
    if !cfg!(test) && !win_shell::is_main_visible(window) {
        win_shell::show_main(window);
    }
    let Some(frame) = MainFrame::capture(window) else {
        return;
    };
    let owner = cx.weak_entity();
    let view = cx.new(move |cx| Mini::new(owner, cx));
    let focus = window.focused(cx);
    let transition_focus = cx.focus_handle();
    let size = window.viewport_size();
    let target = landing([size.width.into(), size.height.into()]);
    let player = cx.entity_id();
    cx.global_mut::<Desktop>().mini = Some(Mode {
        player,
        view,
        frame,
        focus,
        transition_focus,
        still: None,
        target,
        phase: 0.,
        last: None,
        compact: false,
        popup: false,
        displacement: [0; 2],
        returning: false,
    });
    cx.notify();
}

pub(crate) fn render_mode(
    state: &mut AppState,
    win: &mut Window,
    cx: &mut Context<AppState>,
) -> Option<gpui::Stateful<gpui::Div>> {
    let mut m = cx.global_mut::<Desktop>().mini.take()?;
    let now = Instant::now();
    if m.last.is_none() {
        if !state.reduced {
            m.still = win.render_to_image().ok().and_then(|img| {
                let (w, h) = img.dimensions();
                let mut pixels = img.into_raw();
                if state.desktop_backdrop {
                    straight_alpha(&mut pixels);
                }
                crate::visual::rgba_vec_to_render_image(pixels, w, h)
            });
        }
        state.reset_visual_clock();
        // The transition uses the still captured above. The compact window
        // no longer samples the full-size backdrop or its glass feed.
        state.stage_backdrop.clear(win);
        state.wallpaper_backdrop.clear(win);
        state.engine.set_meters_active(false);
        window_chrome::compact_chrome(win, true);
        window_chrome::set_desktop_blur(win, false);
        win.set_background_appearance(gpui::WindowBackgroundAppearance::Transparent);
    }
    if m.returning && m.compact {
        m.displacement = m.frame.begin_restore(win);
        m.compact = false;
        m.last = Some(now);
    }
    let dt = m
        .last
        .replace(now)
        .map_or(0., |t| now.duration_since(t).as_secs_f32());
    let target = if m.returning { 0. } else { 1. };
    if state.reduced || m.still.is_none() {
        m.phase = target;
    } else {
        m.phase = (m.phase + if m.returning { -dt / 0.29 } else { dt / 0.275 }).clamp(0., 1.);
    }
    #[cfg(test)]
    if !m.compact {
        capture::record_frame(m.returning);
    }
    if m.returning && m.phase <= 0. {
        if m.popup {
            m.frame.restore(win);
            win.bounds_changed(cx);
        }
        if let Some(img) = m.still.take() {
            let _ = win.drop_image(img);
        }
        window_chrome::compact_chrome(win, false);
        m.focus.as_ref().unwrap_or(&state.hub_focus).focus(win, cx);
        return None;
    }
    if !m.compact && m.displacement != [0; 2] {
        m.frame.translate(
            win,
            m.displacement
                .map(|v| (v as f32 * ease(m.phase)).round() as i32),
        );
    }
    if !m.returning && !m.compact && m.phase >= 1. {
        if !m.frame.compact(win, [m.target[0], m.target[1], W, H], 24.) {
            m.frame.restore(win);
            win.bounds_changed(cx);
            window_chrome::compact_chrome(win, false);
            if let Some(img) = m.still.take() {
                let _ = win.drop_image(img);
            }
            m.focus.as_ref().unwrap_or(&state.hub_focus).focus(win, cx);
            return None;
        }
        win.bounds_changed(cx);
        m.compact = true;
        m.popup = true;
        m.view.read(cx).focus.clone().focus(win, cx);
        win.request_animation_frame();
    }
    let mut root = div().id("compact-player").relative().size_full();
    if m.compact {
        root = root.child(
            div()
                .absolute()
                .left(px(m.target[0]))
                .top(px(m.target[1]))
                .w(px(W))
                .h(px(H))
                .flex_none()
                .child(surface(state, 24.))
                .child(m.view.clone()),
        );
    } else {
        win.request_transition_frame();
        // The shrinking picture is inert. The pointer shield at the end of
        // this branch cannot by itself prevent a focused key-up from firing.
        if !m.transition_focus.is_focused(win) {
            m.transition_focus.focus(win, cx);
        }
        root = root.track_focus(&m.transition_focus).on_key_down(|event, win, cx| {
            if event.keystroke.key == "escape" && !event.is_held {
                restore_main(cx);
                win.prevent_default();
                cx.stop_propagation();
            }
        });
        let size = win.viewport_size();
        let [x, y, w, h] = pose([size.width.into(), size.height.into()], m.target, m.phase);
        let (material, picture) = layer_opacities(m.phase);
        let controls = ease((m.phase - 0.63) / 0.30);
        let curve = 24. * ease(m.phase);
        let mut plate = div()
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(w))
            .h(px(h))
            .rounded(px(curve))
            .overflow_hidden();
        if material > 0. {
            plate = plate.child(
                div()
                    .absolute()
                    .inset_0()
                    .opacity(material)
                    .child(surface(state, curve)),
            );
        }
        if let Some(image) = m.still.as_ref().filter(|_| picture > 0.) {
            plate = plate.child(
                gpui::img(image.clone())
                    .absolute()
                    .inset_0()
                    .size_full()
                    .object_fit(gpui::ObjectFit::Cover)
                    .rounded(px(curve))
                    .opacity(picture),
            );
        }
        if controls > 0. {
            plate = plate.child(
                div()
                    .absolute()
                    .left(px((w - W) * 0.5))
                    .top(px((h - H) * 0.5))
                    .w(px(W))
                    .h(px(H))
                    .opacity(controls)
                    .child(m.view.clone()),
            );
        }
        root = root
            .child(plate)
            .child(div().absolute().inset_0().occlude());
    }
    cx.global_mut::<Desktop>().mini = Some(m);
    Some(root)
}

#[test]
fn contracts_the_entire_workspace_and_reverses_without_a_jump() {
    for size in [[640., 420.], [1280., 720.], [1920., 1080.]] {
        let dest = landing(size);
        assert_eq!(pose(size, dest, 0.), [0., 0., size[0], size[1]]);
        assert_eq!(pose(size, dest, 1.), [dest[0], dest[1], W, H]);
        for i in 0..=60 {
            let [x, y, w, h] = pose(size, dest, i as f32 / 60.);
            assert!(x >= 0. && y >= 0. && x + w <= size[0] + 0.01 && y + h <= size[1] + 0.01);
        }
    }
}

#[test]
fn each_crossfade_frame_keeps_the_glass_covered() {
    assert_eq!(layer_opacities(0.), (0., 1.));
    assert_eq!(layer_opacities(1.), (1., 0.));
    for i in 0..=1000 {
        let (glass, picture) = layer_opacities(i as f32 / 1000.);
        for opacity in [0.3, 0.65, 0.93, 1.] {
            let coverage = picture + (1. - picture) * glass * opacity;
            assert!(coverage + 1e-6 >= opacity);
        }
    }
}

#[test]
fn translucent_snapshot_does_not_apply_alpha_twice() {
    let mut pixels = [60, 80, 100, 128, 0, 0, 0, 0, 30, 40, 50, 255];
    straight_alpha(&mut pixels);
    assert_eq!(pixels, [120, 159, 199, 128, 0, 0, 0, 0, 30, 40, 50, 255]);
}

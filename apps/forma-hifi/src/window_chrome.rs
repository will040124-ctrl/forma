//! Themed controls with native Windows caption hit targets.

use forma_ui::{ControlFeedback, ControlPalette, ReliefKind, ReliefMotion};
use gpui::{
    PathBuilder, Window, WindowControlArea, canvas, div, linear_color_stop, linear_gradient, point,
    prelude::*, px, rgb,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Dwm::{
    DWMNCRP_DISABLED, DWMWA_BORDER_COLOR, DWMWA_NCRENDERING_POLICY, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DWMWINDOWATTRIBUTE, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{CreateRoundRectRgn, DeleteObject, HGDIOBJ, SetWindowRgn};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetCursorPos, GetWindowLongPtrW, GetWindowRect, HWND_NOTOPMOST, HWND_TOPMOST,
    SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowLongPtrW, SetWindowPos,
    WS_EX_APPWINDOW, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
};

pub(crate) const HEIGHT: f32 = 38.0;
const CAPTION_COVERAGE: f32 = 0.82;

fn with_hwnd(window: &Window, apply: impl FnOnce(HWND)) {
    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    if let RawWindowHandle::Win32(native) = handle.as_raw() {
        apply(HWND(native.hwnd.get() as *mut _));
    }
}

fn set(hwnd: HWND, attribute: DWMWINDOWATTRIBUTE, value: u32) {
    // The DWORD lives for the synchronous call. Older Windows versions can reject an attribute.
    let _ = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            attribute,
            (&raw const value).cast(),
            size_of::<u32>() as u32,
        )
    };
}

fn colorref(rgb: u32) -> u32 {
    rgb.swap_bytes() >> 8
}

pub(crate) fn main_frame(window: &Window, palette: ControlPalette, light: bool) {
    with_hwnd(window, |hwnd| {
        set(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, u32::from(!light));
        set(hwnd, DWMWA_BORDER_COLOR, colorref(palette.border));
    });
}

/// Enables or disables Windows 11 Acrylic system backdrop blur behind transparent windows.
pub(crate) fn set_desktop_blur(window: &Window, enabled: bool) {
    const DWMWA_SYSTEMBACKDROP_TYPE: DWMWINDOWATTRIBUTE = DWMWINDOWATTRIBUTE(38);
    const DWMSBT_NONE: u32 = 1;
    const DWMSBT_TRANSIENTWINDOW: u32 = 3;
    with_hwnd(window, |hwnd| {
        set(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            if enabled { DWMSBT_TRANSIENTWINDOW } else { DWMSBT_NONE },
        );
    });
}

fn suppress_system_frame(hwnd: HWND) {
    const DWM_COLOR_NONE: u32 = 0xffff_fffe;
    set(hwnd, DWMWA_BORDER_COLOR, DWM_COLOR_NONE);
    set(hwnd, DWMWA_NCRENDERING_POLICY, DWMNCRP_DISABLED.0 as u32);
    set(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND.0 as u32);
}

/// While the main surface contracts, only the application draws its edge.
pub(crate) fn compact_chrome(window: &Window, compact: bool) {
    use windows::Win32::Graphics::Dwm::{
        DWMWA_TRANSITIONS_FORCEDISABLED, DWMWCP_DEFAULT, DWMNCRP_USEWINDOWSTYLE,
    };
    with_hwnd(window, |hwnd| {
        set(hwnd, DWMWA_TRANSITIONS_FORCEDISABLED, u32::from(compact));
        if compact {
            suppress_system_frame(hwnd);
        } else {
            set(hwnd, DWMWA_NCRENDERING_POLICY, DWMNCRP_USEWINDOWSTYLE.0 as u32);
            set(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DEFAULT.0 as u32);
        }
    });
}

pub(crate) fn lyrics_frame(
    window: &Window,
    radius: Option<f32>,
    click_through: bool,
    always_on_top: bool,
) {
    with_hwnd(window, |hwnd| {
        suppress_system_frame(hwnd);
        let mut ex_style = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32;
        ex_style = (ex_style | WS_EX_TOOLWINDOW.0) & !WS_EX_APPWINDOW.0;
        if click_through {
            // DirectComposition (`WS_EX_NOREDIRECTIONBITMAP`) windows require
            // `WS_EX_LAYERED | WS_EX_TRANSPARENT` together so Windows passes
            // mouse hits and wheel events through to underlying applications.
            ex_style |= WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0;
        } else {
            ex_style &= !(WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0);
        }
        let _ = unsafe { SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex_style as isize) };
        let insert_after = if always_on_top { HWND_TOPMOST } else { HWND_NOTOPMOST };
        let _ = unsafe {
            SetWindowPos(
                hwnd,
                Some(insert_after),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            )
        };
        let Some(radius) = radius else {
            // The text-only popup has no visible silhouette to clip.
            let _ = unsafe { SetWindowRgn(hwnd, None, true) };
            return;
        };
        let diameter = (2.0 * radius * window.scale_factor()).round() as i32;
        // A popup with custom chrome needs its window surface clipped, including
        // the composition target underneath GPUI's element backgrounds.
        let mut rect = RECT::default();
        if unsafe { GetWindowRect(hwnd, &mut rect) }.is_err() {
            return;
        }
        let region = unsafe {
            CreateRoundRectRgn(
                0,
                0,
                rect.right - rect.left + 1,
                rect.bottom - rect.top + 1,
                diameter,
                diameter,
            )
        };
        if !region.is_invalid() && unsafe { SetWindowRgn(hwnd, Some(region), true) } == 0 {
            // Windows takes ownership only on success.
            let _ = unsafe { DeleteObject(HGDIOBJ(region.0)) };
        }
    });
}

pub(crate) fn cursor_in_top_center(window: &Window, width: f32, height: f32) -> bool {
    let mut inside = false;
    with_hwnd(window, |hwnd| {
        let mut pt = POINT::default();
        let mut rect = RECT::default();
        if unsafe { GetCursorPos(&mut pt) }.is_ok()
            && unsafe { GetWindowRect(hwnd, &mut rect) }.is_ok()
        {
            let scale = window.scale_factor();
            let half_w = (width * scale * 0.5).round() as i32;
            let h = (height * scale).round() as i32;
            let cx = (rect.left + rect.right) / 2;
            inside = pt.x >= cx - half_w
                && pt.x <= cx + half_w
                && pt.y >= rect.top
                && pt.y <= rect.top + h;
        }
    });
    inside
}

pub(crate) fn titlebar(
    window: &Window,
    palette: ControlPalette,
    transparent: bool,
    reduced: bool,
    navigation: gpui::AnyElement,
    switcher: gpui::AnyElement,
) -> impl IntoElement {
    let foreground = if window.is_window_active() {
        palette.text
    } else if transparent {
        palette.glass_text_muted()
    } else {
        palette.text_muted
    };
    let maximized = window.is_maximized();
    let button = |id, area, strokes: &'static [&'static [(f32, f32)]]| {
        let close = matches!(area, WindowControlArea::Close);
        let motion = ReliefMotion::default();
        let ink = motion.clone();
        div()
            .id(id)
            .window_control_area(area)
            .relative()
            .w(px(36.0))
            .h(px(28.0))
            .rounded(px(7.0))
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_center()
            .text_color(rgb(foreground))
            .when(close, |d| d.hover(move |s| s.text_color(rgb(palette.error))))
            // Only observe pointer events. Windows owns activation, including
            // drag-off cancellation and the maximize button's snap flyout.
            .relief_feedback(palette, false, reduced, ReliefKind::Inscription, motion.clone())
            .child(motion.wrap(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        let mut path = PathBuilder::default().with_style(gpui::PathStyle::Stroke(
                            gpui::StrokeOptions {
                                line_width: 1.25,
                                line_cap: gpui::LineCap::Round,
                                line_join: gpui::LineJoin::Round,
                                miter_limit: 4.0,
                            },
                        ));
                        for (first, rest) in
                            strokes.iter().filter_map(|stroke| stroke.split_first())
                        {
                            let at = |&(x, y): &(f32, f32)| bounds.origin + point(px(x), px(y));
                            path.move_to(at(first));
                            for point in rest {
                                path.line_to(at(point));
                            }
                        }
                        let color = window.text_style().color.to_rgb();
                        ink.paint_paths(window, &[path.build().ok()], u32::from(color) >> 8, color.a, palette);
                    },
                )
                .size(px(14.0)),
            ))
    };
    div()
        .h(px(HEIGHT))
        .w_full()
        .flex_none()
        .flex()
        .items_center()
        .when(!transparent, |bar| {
            bar.border_b_1()
                .border_color(rgb(palette.border))
                .bg(rgb(palette.surface))
        })
        .when(transparent, |bar| {
            // DWM can blur the desktop but cannot guarantee its brightness.
            // Give the whole caption one continuous fade with no independent
            // button plates. The canvas inserts no hitbox in the drag zone.
            let extent = HEIGHT + 26.;
            let surface = rgb(palette.surface);
            bar.relative().child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, w, _| {
                        let wash = linear_gradient(
                            180.,
                            linear_color_stop(surface.opacity(CAPTION_COVERAGE), (HEIGHT - 3.) / extent),
                            linear_color_stop(surface.opacity(0.), 1.),
                        );
                        w.paint_quad(gpui::fill(bounds, wash));
                    },
                )
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .h(px(extent)),
            )
        })
        .child(
            div()
                .window_control_area(WindowControlArea::Drag)
                .h_full()
                .w(px(98.0))
                .flex_none()
                .pl(px(16.0))
                .flex()
                .items_center()
                .id("chrome:wordmark")
                .aria_label("forma")
                .child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, _, window, cx| {
                            let _ = window.paint_svg(
                                bounds,
                                "forma-wordmark.svg".into(),
                                Some(include_bytes!("../resources/forma-wordmark.svg")),
                                gpui::TransformationMatrix::unit(),
                                rgb(foreground).into(),
                                cx,
                            );
                        },
                    )
                    .w(px(71.0))
                    .h(px(27.25)),
                ),
        )
        .child(navigation)
        // Balance the 168px start group against the 123px caption controls.
        .child(div().window_control_area(WindowControlArea::Drag).h_full().flex_1().min_w_0())
        .child(switcher)
        .child(div().window_control_area(WindowControlArea::Drag).h_full().flex_1().min_w_0().mr(px(45.)))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(4.0))
                .pr(px(7.0))
                .child(button(
                    "chrome:minimize",
                    WindowControlArea::Min,
                    &[&[(2.0, 7.0), (12.0, 7.0)]],
                ))
                .child(button(
                    "chrome:maximize",
                    WindowControlArea::Max,
                    if maximized {
                        &[
                            &[
                                (5.0, 4.0),
                                (5.0, 2.0),
                                (12.0, 2.0),
                                (12.0, 9.0),
                                (10.0, 9.0),
                            ],
                            &[(2.0, 5.0), (9.0, 5.0), (9.0, 12.0), (2.0, 12.0), (2.0, 5.0)],
                        ]
                    } else {
                        &[&[
                            (2.0, 2.0),
                            (12.0, 2.0),
                            (12.0, 12.0),
                            (2.0, 12.0),
                            (2.0, 2.0),
                        ]]
                    },
                ))
                .child(button(
                    "chrome:close",
                    WindowControlArea::Close,
                    &[&[(3.0, 3.0), (11.0, 11.0)], &[(11.0, 3.0), (3.0, 11.0)]],
                )),
        )
}

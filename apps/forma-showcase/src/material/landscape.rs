//! Each scene has one softly focused stage for the swatches and a more
//! diffuse copy for reading surfaces. Both use the same viewport mapping.

use super::*;

pub(super) struct Scene {
    pub stage: GlassBackdropFrame,
    pub diffuse: GlassBackdropFrame,
}

pub(super) fn scene(dusk: bool, cx: &gpui::App) -> Scene {
    // The ridges extend beyond the viewport to keep the blur smooth at
    // the edges. Lower resolution suffices for the more diffuse frame.
    let [sky, horizon, sun, ridge, slope, shore, water] = if dusk {
        [
            "#273859", "#e99883", "#ffdfae", "#956878", "#575375", "#223e59", "#152435",
        ]
    } else {
        [
            "#84a8bb", "#f4d6b5", "#fff8de", "#9cacae", "#7496a2", "#487a80", "#365e66",
        ]
    };
    let render = |blur: u32, scale: f32, stamp: u64| {
        let svg = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="720" height="480">
          <defs>
            <linearGradient id="sky" x2="0" y2="1">
              <stop stop-color="{sky}"/><stop offset=".34" stop-color="{horizon}"/>
              <stop offset=".64" stop-color="{slope}"/><stop offset="1" stop-color="{water}"/>
            </linearGradient>
            <radialGradient id="glow">
              <stop stop-color="{sun}" stop-opacity=".84"/><stop offset="1" stop-color="{sun}" stop-opacity="0"/>
            </radialGradient>
            <linearGradient id="land" x2=".15" y2="1">
              <stop stop-color="{ridge}"/><stop offset=".58" stop-color="{shore}"/>
              <stop offset="1" stop-color="{water}"/>
            </linearGradient>
            <linearGradient id="shore" x2=".1" y2="1">
              <stop stop-color="{shore}"/><stop offset="1" stop-color="{water}"/>
            </linearGradient>
            <filter id="mist" filterUnits="userSpaceOnUse" x="-90" y="-90" width="900" height="660"
                    color-interpolation-filters="sRGB">
              <feGaussianBlur stdDeviation="{blur}"/>
            </filter>
          </defs>
          <path fill="url(#sky)" d="M0 0H720V480H0Z"/>
          <ellipse fill="url(#glow)" cx="531" cy="145" rx="300" ry="167"/>
          <g filter="url(#mist)">
            <path fill="url(#land)" opacity=".84"
                  d="M-90 64C85 89 98 193 245 147S352 108 427 147S619 111 810 87V570H-90Z"/>
            <path fill="{slope}" opacity=".78"
                  d="M-90 134C54 98 149 206 258 189S362 132 453 169S641 152 810 122V570H-90Z"/>
            <path fill="url(#shore)" opacity=".93"
                  d="M-90 160C76 126 109 192 249 235S534 131 810 177V570H-90Z"/>
            <ellipse fill="url(#glow)" opacity=".26" cx="495" cy="239" rx="262" ry="70"/>
            <path fill="url(#shore)" opacity=".84"
                  d="M-90 167C66 189 134 259 329 268S606 213 810 202V570H-90Z"/>
            <path fill="{water}" opacity=".44"
                  d="M-90 247C114 294 202 397 444 362S649 268 810 257V570H-90Z"/>
          </g>
        </svg>"##
        );
        GlassBackdropFrame {
            image: cx
                .svg_renderer()
                .render_single_frame(svg.as_bytes(), scale)
                .expect("valid embedded landscape"),
            stamp,
        }
    };
    let stamp = if dusk { 3 } else { 1 };
    Scene {
        stage: render(4, 0.375, stamp),
        diffuse: render(24, 0.125, stamp + 1),
    }
}

pub(super) fn background(frame: &GlassBackdropFrame) -> impl IntoElement + use<> {
    let image = frame.image.clone();
    gpui::canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let _ = window.paint_image(bounds, bounds, gpui::Corners::all(px(0.)), image, 0, false);
        },
    )
    .absolute()
    .inset_0()
}

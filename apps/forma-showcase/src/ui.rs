//! Shared layout helpers. Every color comes from `ControlPalette` and every
//! size from `ControlMetrics` or the 4 px spacing scale.

use forma_ui::{ControlMetrics, ControlPalette};
use gpui::{Div, div, prelude::*, px, rgb};

pub fn column(gap: f32) -> Div {
    div().flex().flex_col().gap(px(gap))
}

pub fn row(gap: f32) -> Div {
    div().flex().flex_row().items_center().gap(px(gap))
}

pub fn heading(palette: ControlPalette, text: impl Into<String>) -> Div {
    div()
        .text_size(px(20.0))
        .text_color(rgb(palette.text))
        .child(text.into())
}

pub fn section_title(palette: ControlPalette, metrics: ControlMetrics, text: impl Into<String>) -> Div {
    div()
        .text_size(px(metrics.title_size))
        .text_color(rgb(palette.text))
        .child(text.into())
}

pub fn body(palette: ControlPalette, metrics: ControlMetrics, text: impl Into<String>) -> Div {
    div()
        .text_size(px(metrics.body_size))
        .text_color(rgb(palette.text))
        .child(text.into())
}

pub fn meta(palette: ControlPalette, metrics: ControlMetrics, text: impl Into<String>) -> Div {
    div()
        .text_size(px(metrics.meta_size))
        .text_color(rgb(palette.text_muted))
        .child(text.into())
}

/// A content section: one flat card surface, a title and a one-line note.
pub fn section(
    palette: ControlPalette,
    metrics: ControlMetrics,
    title: impl Into<String>,
    note: impl Into<String>,
) -> Div {
    column(12.0)
        .p(px(metrics.card_padding))
        .rounded(px(metrics.card_radius))
        .bg(rgb(palette.card))
        .child(
            column(2.0)
                .child(section_title(palette, metrics, title))
                .child(meta(palette, metrics, note)),
        )
}

/// Live value readout. Keeps numeric evidence next to the control that produced it.
pub fn readout(palette: ControlPalette, metrics: ControlMetrics, text: impl Into<String>) -> Div {
    div()
        .px(px(8.0))
        .py(px(6.0))
        .rounded(px(metrics.control_radius))
        .bg(rgb(palette.surface))
        .text_size(px(metrics.meta_size))
        .text_color(rgb(palette.text_muted))
        .child(text.into())
}

/// Small caption above a control, so a demo never shows an unlabelled widget.
pub fn field(
    palette: ControlPalette,
    metrics: ControlMetrics,
    label: impl Into<String>,
    control: impl IntoElement,
) -> Div {
    column(6.0)
        .child(meta(palette, metrics, label))
        .child(control)
}

/// The application's own synthetic scene. `MaterialSurface` samples exactly this
/// buffer — it is not a capture of any foreign window.
pub fn scene(width: usize, height: usize) -> Vec<u8> {
    let mut pixels = vec![0u8; width * height * 4];
    for y in 0..height {
        for x in 0..width {
            let fx = x as f32 / width as f32;
            let fy = y as f32 / height as f32;
            let band = ((fx * 3.0 + fy * 5.0) * std::f32::consts::PI).sin() * 0.5 + 0.5;
            let glow = (1.0 - ((fx - 0.3).powi(2) + (fy - 0.26).powi(2)).sqrt() * 1.7).clamp(0.0, 1.0);
            let block = if ((x / 48) + (y / 48)) % 2 == 0 { 1.0 } else { 0.74 };
            let i = (y * width + x) * 4;
            pixels[i] = (28.0 + 116.0 * band * block + 104.0 * glow).min(255.0) as u8;
            pixels[i + 1] = (46.0 + 84.0 * block + 70.0 * glow + 24.0 * band).min(255.0) as u8;
            pixels[i + 2] = (78.0 + 126.0 * fy + 52.0 * glow).min(255.0) as u8;
            pixels[i + 3] = 255;
        }
    }
    pixels
}
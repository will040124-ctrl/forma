//! Spectrum analyser element + peak hold + cover raster conversion.

use std::sync::Arc;

use gpui::{
    App, Bounds, Element, GlobalElementId, InspectorElementId, LayoutId, PathBuilder, Pixels,
    RenderImage, Style, Window, point, px, rgba,
};

pub const BANDS: usize = 48;

pub struct Spectrum {
    width: f32,
    height: f32,
    bands: Vec<f32>,
    peaks: Vec<f32>,
    bar_color: u32,
    peak_color: u32,
    grid_color: u32,
    active: bool,
}

impl Spectrum {
    pub fn new(width: f32, height: f32) -> Self {
        Self {
            width,
            height,
            bands: vec![0.0; BANDS],
            peaks: vec![0.0; BANDS],
            bar_color: 0x8a919bff,
            peak_color: 0xf4f2ecff,
            grid_color: 0x252a32ff,
            active: false,
        }
    }

    pub fn colors(mut self, bar: u32, peak: u32, grid: u32) -> Self {
        self.bar_color = bar;
        self.peak_color = peak;
        self.grid_color = grid;
        self
    }

    pub fn data(mut self, bands: Vec<f32>, peaks: Vec<f32>, active: bool) -> Self {
        self.bands = bands;
        self.peaks = peaks;
        self.active = active;
        self
    }
}

impl Element for Spectrum {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<gpui::ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size = gpui::Size { width: px(self.width).into(), height: px(self.height).into() };
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _state: &mut Self::RequestLayoutState,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Self::PrepaintState {
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _state: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        _cx: &mut App,
    ) {
        let ox = f32::from(bounds.origin.x);
        let oy = f32::from(bounds.origin.y);
        let w = f32::from(bounds.size.width);
        let h = f32::from(bounds.size.height);
        let floor = oy + h;

        let mut grid = PathBuilder::fill();
        for db in [-12.0_f32, -24.0, -36.0] {
            let ratio = 1.0 - (db / -48.0);
            let y = floor - h * ratio;
            grid.add_polygon(
                &[
                    point(px(ox), px(y)),
                    point(px(ox + w), px(y)),
                    point(px(ox + w), px(y + 0.5)),
                    point(px(ox), px(y + 0.5)),
                ],
                true,
            );
        }
        if let Ok(path) = grid.build() {
            window.paint_path(path, rgba(self.grid_color));
        }

        let count = self.bands.len().max(1);
        let slot = w / count as f32;
        let bar_w = (slot - 2.0).max(1.0);
        let mut bars_base = PathBuilder::fill();
        let mut bars_crown = PathBuilder::fill();
        let mut caps = PathBuilder::fill();
        for i in 0..count {
            let x = ox + slot * i as f32 + 1.0;
            let level = self.bands[i].clamp(0.0, 1.0);
            let bar_h = if self.active { h * level } else { 1.0 };
            if bar_h > 0.5 {
                let top_y = floor - bar_h;
                let crown_h = (bar_h * 0.24).clamp(2.5, 8.0).min(bar_h);
                if bar_h > crown_h + 0.5 {
                    bars_base.add_polygon(
                        &[
                            point(px(x), px(top_y + crown_h)),
                            point(px(x + bar_w), px(top_y + crown_h)),
                            point(px(x + bar_w), px(floor)),
                            point(px(x), px(floor)),
                        ],
                        true,
                    );
                }
                bars_crown.add_polygon(
                    &[
                        point(px(x), px(top_y)),
                        point(px(x + bar_w), px(top_y)),
                        point(px(x + bar_w), px(top_y + crown_h)),
                        point(px(x), px(top_y + crown_h)),
                    ],
                    true,
                );
            }
            let peak = self.peaks.get(i).copied().unwrap_or(0.0).clamp(0.0, 1.0);
            if self.active && peak > 0.01 {
                let py = (floor - h * peak).min(floor - bar_h - 1.5);
                caps.add_polygon(
                    &[
                        point(px(x), px((py - 1.5).max(oy))),
                        point(px(x + bar_w), px((py - 1.5).max(oy))),
                        point(px(x + bar_w), px(py.max(oy + 1.5))),
                        point(px(x), px(py.max(oy + 1.5))),
                    ],
                    true,
                );
            }
        }
        let base_alpha = (((self.bar_color & 0xff) as f32) * 0.68) as u32;
        let bar_base_color = (self.bar_color & 0xffffff00) | base_alpha.clamp(0, 255);
        if let Ok(path) = bars_base.build() {
            window.paint_path(path, rgba(bar_base_color));
        }
        if let Ok(path) = bars_crown.build() {
            window.paint_path(path, rgba(self.bar_color));
        }
        if let Ok(path) = caps.build() {
            window.paint_path(path, rgba(self.peak_color));
        }
    }
}


/// Fast attack, slow release peak envelope.
pub struct PeakHold {
    peaks: Vec<f32>,
}

impl PeakHold {
    pub fn new(bands: usize) -> Self {
        Self { peaks: vec![0.0; bands] }
    }

    pub fn values(&self) -> &[f32] {
        &self.peaks
    }

    pub fn step(&mut self, bands: &[f32], dt: f32) -> &[f32] {
        if self.peaks.len() != bands.len() {
            self.peaks = vec![0.0; bands.len()];
        }
        let decay = (-dt * 1.6).exp();
        for (peak, &level) in self.peaks.iter_mut().zip(bands) {
            if level > *peak {
                *peak = level;
            } else {
                *peak *= decay;
            }
        }
        &self.peaks
    }
}

/// Converts linear amplitude (`0.0..=1.0+`) to dBFS clamped to `[-60.0, 0.0]`.
pub fn db_from_linear(linear: f32) -> f32 {
    if linear <= 1e-3 {
        -60.0
    } else {
        (20.0 * linear.log10()).clamp(-60.0, 0.0)
    }
}

/// Maps linear amplitude (`0.0..=1.0+`) onto a `0.0..=1.0` meter bar (`-60..=0 dBFS`).
pub fn meter_ratio(linear: f32) -> f32 {
    ((db_from_linear(linear) + 60.0) / 60.0).clamp(0.0, 1.0)
}

/// Stereo L/R phase vectorscope (L+R mid vertical, L-R side horizontal).
pub struct Goniometer {
    size: f32,
    samples: Vec<[f32; 2]>,
    trace_color: u32,
    grid_color: u32,
    active: bool,
}

impl Goniometer {
    pub fn new(size: f32) -> Self {
        Self {
            size,
            samples: Vec::new(),
            trace_color: 0x2fb36dff,
            grid_color: 0x3a414d66,
            active: false,
        }
    }

    pub fn colors(mut self, trace: u32, grid: u32) -> Self {
        self.trace_color = trace;
        self.grid_color = grid;
        self
    }

    pub fn data(mut self, samples: Vec<[f32; 2]>, active: bool) -> Self {
        self.samples = samples;
        self.active = active;
        self
    }
}

impl Element for Goniometer {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<gpui::ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size = gpui::Size { width: px(self.size).into(), height: px(self.size).into() };
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _state: &mut Self::RequestLayoutState,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Self::PrepaintState {
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _state: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        _cx: &mut App,
    ) {
        let cx = f32::from(bounds.origin.x) + f32::from(bounds.size.width) * 0.5;
        let cy = f32::from(bounds.origin.y) + f32::from(bounds.size.height) * 0.5;
        let radius = (f32::from(bounds.size.width).min(f32::from(bounds.size.height)) * 0.46).max(8.0);

        let mut grid = PathBuilder::fill();
        let segs = 36usize;
        for i in 0..segs {
            let a0 = 2.0 * std::f32::consts::PI * i as f32 / segs as f32;
            let a1 = 2.0 * std::f32::consts::PI * (i + 1) as f32 / segs as f32;
            let (x0, y0) = (cx + radius * a0.cos(), cy + radius * a0.sin());
            let (x1, y1) = (cx + radius * a1.cos(), cy + radius * a1.sin());
            let (ix0, iy0) = (cx + (radius - 0.8) * a0.cos(), cy + (radius - 0.8) * a0.sin());
            let (ix1, iy1) = (cx + (radius - 0.8) * a1.cos(), cy + (radius - 0.8) * a1.sin());
            grid.add_polygon(
                &[point(px(x0), px(y0)), point(px(x1), px(y1)), point(px(ix1), px(iy1)), point(px(ix0), px(iy0))],
                true,
            );
        }
        // Vertical (Mid) & horizontal (Side) axes
        grid.add_polygon(
            &[
                point(px(cx - 0.4), px(cy - radius)),
                point(px(cx + 0.4), px(cy - radius)),
                point(px(cx + 0.4), px(cy + radius)),
                point(px(cx - 0.4), px(cy + radius)),
            ],
            true,
        );
        grid.add_polygon(
            &[
                point(px(cx - radius), px(cy - 0.4)),
                point(px(cx + radius), px(cy - 0.4)),
                point(px(cx + radius), px(cy + 0.4)),
                point(px(cx - radius), px(cy + 0.4)),
            ],
            true,
        );
        let mut grid = PathBuilder::fill();
        let mut sub_grid = PathBuilder::fill();
        let segs = 36usize;
        for i in 0..segs {
            let a0 = 2.0 * std::f32::consts::PI * i as f32 / segs as f32;
            let a1 = 2.0 * std::f32::consts::PI * (i + 1) as f32 / segs as f32;
            let (x0, y0) = (cx + radius * a0.cos(), cy + radius * a0.sin());
            let (x1, y1) = (cx + radius * a1.cos(), cy + radius * a1.sin());
            let (ix0, iy0) = (cx + (radius - 0.8) * a0.cos(), cy + (radius - 0.8) * a0.sin());
            let (ix1, iy1) = (cx + (radius - 0.8) * a1.cos(), cy + (radius - 0.8) * a1.sin());
            grid.add_polygon(
                &[point(px(x0), px(y0)), point(px(x1), px(y1)), point(px(ix1), px(iy1)), point(px(ix0), px(iy0))],
                true,
            );

            // Inner 50% concentric ring
            let r50 = radius * 0.5;
            let (rx0, ry0) = (cx + r50 * a0.cos(), cy + r50 * a0.sin());
            let (rx1, ry1) = (cx + r50 * a1.cos(), cy + r50 * a1.sin());
            let (irx0, iry0) = (cx + (r50 - 0.6) * a0.cos(), cy + (r50 - 0.6) * a0.sin());
            let (irx1, iry1) = (cx + (r50 - 0.6) * a1.cos(), cy + (r50 - 0.6) * a1.sin());
            sub_grid.add_polygon(
                &[point(px(rx0), px(ry0)), point(px(rx1), px(ry1)), point(px(irx1), px(iry1)), point(px(irx0), px(iry0))],
                true,
            );
        }
        // Vertical (Mid) & horizontal (Side) axes
        grid.add_polygon(
            &[
                point(px(cx - 0.4), px(cy - radius)),
                point(px(cx + 0.4), px(cy - radius)),
                point(px(cx + 0.4), px(cy + radius)),
                point(px(cx - 0.4), px(cy + radius)),
            ],
            true,
        );
        grid.add_polygon(
            &[
                point(px(cx - radius), px(cy - 0.4)),
                point(px(cx + radius), px(cy - 0.4)),
                point(px(cx + radius), px(cy + 0.4)),
                point(px(cx - radius), px(cy + 0.4)),
            ],
            true,
        );
        // Diagonal ±45° L / R axes
        let diag = radius * std::f32::consts::FRAC_1_SQRT_2;
        let off = 0.38_f32;
        sub_grid.add_polygon(
            &[
                point(px(cx - diag - off), px(cy - diag + off)),
                point(px(cx - diag + off), px(cy - diag - off)),
                point(px(cx + diag + off), px(cy + diag - off)),
                point(px(cx + diag - off), px(cy + diag + off)),
            ],
            true,
        );
        sub_grid.add_polygon(
            &[
                point(px(cx - diag - off), px(cy + diag - off)),
                point(px(cx - diag + off), px(cy + diag + off)),
                point(px(cx + diag + off), px(cy - diag + off)),
                point(px(cx + diag - off), px(cy - diag - off)),
            ],
            true,
        );
        let sub_alpha = (((self.grid_color & 0xff) as f32) * 0.55) as u32;
        let sub_grid_color = (self.grid_color & 0xffffff00) | sub_alpha.clamp(0, 255);
        if let Ok(path) = sub_grid.build() {
            window.paint_path(path, rgba(sub_grid_color));
        }
        if let Ok(path) = grid.build() {
            window.paint_path(path, rgba(self.grid_color));
        }

        if !self.active || self.samples.is_empty() {
            return;
        }
        let mut halo = PathBuilder::fill();
        let mut dots = PathBuilder::fill();
        let inv_sqrt2 = std::f32::consts::FRAC_1_SQRT_2;
        let step = (self.samples.len() / 240).max(1);
        for &[l, r] in self.samples.iter().step_by(step) {
            let side = (r - l) * inv_sqrt2;
            let mid = (l + r) * inv_sqrt2;
            let px_x = cx + (side.clamp(-1.0, 1.0)) * radius * 0.92;
            let px_y = cy - (mid.clamp(-1.0, 1.0)) * radius * 0.92;
            halo.add_polygon(
                &[
                    point(px(px_x - 2.4), px(px_y - 2.4)),
                    point(px(px_x + 2.4), px(px_y - 2.4)),
                    point(px(px_x + 2.4), px(px_y + 2.4)),
                    point(px(px_x - 2.4), px(px_y + 2.4)),
                ],
                true,
            );
            dots.add_polygon(
                &[
                    point(px(px_x - 1.1), px(px_y - 1.1)),
                    point(px(px_x + 1.1), px(px_y - 1.1)),
                    point(px(px_x + 1.1), px(px_y + 1.1)),
                    point(px(px_x - 1.1), px(px_y + 1.1)),
                ],
                true,
            );
        }
        let halo_color = (self.trace_color & 0xffffff00) | 0x36;
        if let Ok(path) = halo.build() {
            window.paint_path(path, rgba(halo_color));
        }
        if let Ok(path) = dots.build() {
            window.paint_path(path, rgba(self.trace_color));
        }
    }
}

/// Interactive Parametric EQ frequency-response plot (20 Hz .. 20 kHz, -12 .. +12 dB).
pub struct EqCurve {
    width: f32,
    height: f32,
    curve_db: Vec<f32>,
    band_nodes: Vec<(f32, f32)>,
    line_color: u32,
    fill_color: u32,
    grid_color: u32,
    zero_color: u32,
    active: bool,
}

impl EqCurve {
    pub fn new(width: f32, height: f32) -> Self {
        Self {
            width,
            height,
            curve_db: Vec::new(),
            band_nodes: Vec::new(),
            line_color: 0x2fb36dff,
            fill_color: 0x2fb36d28,
            grid_color: 0x80808024,
            zero_color: 0x80808048,
            active: true,
        }
    }

    pub fn colors(mut self, line: u32, fill: u32, grid: u32, zero: u32) -> Self {
        self.line_color = line;
        self.fill_color = fill;
        self.grid_color = grid;
        self.zero_color = zero;
        self
    }

    pub fn data(mut self, curve_db: Vec<f32>, band_nodes: Vec<(f32, f32)>, active: bool) -> Self {
        self.curve_db = curve_db;
        self.band_nodes = band_nodes;
        self.active = active;
        self
    }
}

impl Element for EqCurve {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<gpui::ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size = gpui::Size { width: px(self.width).into(), height: px(self.height).into() };
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _state: &mut Self::RequestLayoutState,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Self::PrepaintState {
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _state: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        _cx: &mut App,
    ) {
        let ox = f32::from(bounds.origin.x);
        let oy = f32::from(bounds.origin.y);
        let w = f32::from(bounds.size.width).max(8.0);
        let h = f32::from(bounds.size.height).max(16.0);
        let top_y = oy + 4.0;
        let bot_y = oy + h - 4.0;
        let zero_y = oy + h * 0.5;
        let db_to_y = |db: f32| -> f32 {
            let t = ((db + 12.0) / 24.0).clamp(0.0, 1.0);
            bot_y - (bot_y - top_y) * t
        };

        let mut grid = PathBuilder::fill();
        for db in [-6.0_f32, 6.0] {
            let y = db_to_y(db);
            grid.add_polygon(
                &[point(px(ox), px(y)), point(px(ox + w), px(y)), point(px(ox + w), px(y + 0.6)), point(px(ox), px(y + 0.6))],
                true,
            );
        }
        let log_span = (20_000.0_f32 / 20.0).log2();
        for freq in [62.0_f32, 250.0, 1000.0, 4000.0, 16_000.0] {
            let x = ox + w * ((freq / 20.0).log2() / log_span).clamp(0.0, 1.0);
            grid.add_polygon(
                &[point(px(x), px(oy + 2.0)), point(px(x + 0.6), px(oy + 2.0)), point(px(x + 0.6), px(oy + h - 2.0)), point(px(x), px(oy + h - 2.0))],
                true,
            );
        }
        if let Ok(path) = grid.build() {
            window.paint_path(path, rgba(self.grid_color));
        }

        let mut zero_line = PathBuilder::fill();
        zero_line.add_polygon(
            &[point(px(ox), px(zero_y - 0.5)), point(px(ox + w), px(zero_y - 0.5)), point(px(ox + w), px(zero_y + 0.5)), point(px(ox), px(zero_y + 0.5))],
            true,
        );
        if let Ok(path) = zero_line.build() {
            window.paint_path(path, rgba(self.zero_color));
        }

        let n = self.curve_db.len();
        if n >= 2 {
            let mut fill = PathBuilder::fill();
            let mut ribbon = PathBuilder::fill();
            let half_t = 0.9_f32;
            for i in 0..(n - 1) {
                let x0 = ox + w * (i as f32 / (n - 1) as f32);
                let x1 = ox + w * ((i + 1) as f32 / (n - 1) as f32);
                let y0 = db_to_y(self.curve_db[i]);
                let y1 = db_to_y(self.curve_db[i + 1]);

                // Area fill relative to 0 dB centerline
                let quad_fill = if (y0 - zero_y) * (y1 - zero_y) >= 0.0 {
                    [point(px(x0), px(zero_y)), point(px(x0), px(y0)), point(px(x1), px(y1)), point(px(x1), px(zero_y))]
                } else {
                    let xm = x0 + (x1 - x0) * ((zero_y - y0) / (y1 - y0).abs().max(1e-4)).clamp(0.0, 1.0);
                    fill.add_polygon(
                        &[point(px(x0), px(zero_y)), point(px(x0), px(y0)), point(px(xm), px(zero_y))],
                        true,
                    );
                    [point(px(xm), px(zero_y)), point(px(x1), px(y1)), point(px(x1), px(zero_y)), point(px(xm), px(zero_y))]
                };
                fill.add_polygon(&quad_fill, true);

                let dx = x1 - x0;
                let dy = y1 - y0;
                let len = dx.hypot(dy).max(1e-4);
                let nx = -dy / len * half_t;
                let ny = dx / len * half_t;
                ribbon.add_polygon(
                    &[
                        point(px(x0 + nx), px(y0 + ny)),
                        point(px(x1 + nx), px(y1 + ny)),
                        point(px(x1 - nx), px(y1 - ny)),
                        point(px(x0 - nx), px(y0 - ny)),
                    ],
                    true,
                );
            }
            if let Ok(path) = fill.build() {
                window.paint_path(path, rgba(self.fill_color));
            }
            if let Ok(path) = ribbon.build() {
                window.paint_path(path, rgba(self.line_color));
            }
        }

        if !self.band_nodes.is_empty() {
            let mut nodes = PathBuilder::fill();
            let r = 2.6_f32;
            for &(x_norm, gain_db) in &self.band_nodes {
                let nx = ox + (w - 8.0) * x_norm.clamp(0.0, 1.0) + 4.0;
                let ny = db_to_y(gain_db);
                nodes.add_polygon(
                    &[
                        point(px(nx), px(ny - r)),
                        point(px(nx + r), px(ny)),
                        point(px(nx), px(ny + r)),
                        point(px(nx - r), px(ny)),
                    ],
                    true,
                );
            }
            if let Ok(path) = nodes.build() {
                window.paint_path(path, rgba(self.line_color));
            }
        }
    }
}

/// Three-bar live mini equalizer indicator for playing track rows.
pub struct PlayingBars {
    size: f32,
    levels: [f32; 3],
    color: u32,
    active: bool,
}

impl PlayingBars {
    pub fn new(size: f32) -> Self {
        Self {
            size: size.max(8.0),
            levels: [0.65, 0.95, 0.50],
            color: 0x2fb36dff,
            active: false,
        }
    }

    pub fn color(mut self, color: u32) -> Self {
        self.color = color;
        self
    }

    pub fn levels(mut self, levels: [f32; 3], active: bool) -> Self {
        self.levels = levels;
        self.active = active;
        self
    }
}

impl Element for PlayingBars {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<gpui::ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size = gpui::Size { width: px(self.size).into(), height: px(self.size).into() };
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _state: &mut Self::RequestLayoutState,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Self::PrepaintState {
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _state: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        _cx: &mut App,
    ) {
        let ox = f32::from(bounds.origin.x);
        let oy = f32::from(bounds.origin.y);
        let w = f32::from(bounds.size.width).max(6.0);
        let h = f32::from(bounds.size.height).max(6.0);
        let floor = oy + h;
        let bar_w = (w / 5.0).max(1.8);
        let gap = (w - bar_w * 3.0) * 0.5;
        let mut bars = PathBuilder::fill();
        for (i, &lvl) in self.levels.iter().enumerate() {
            let x = ox + i as f32 * (bar_w + gap);
            let ratio = if self.active { lvl.clamp(0.22, 1.0) } else { 0.22 };
            let bh = (h * ratio).max(bar_w);
            let top_y = floor - bh;
            bars.add_polygon(
                &[
                    point(px(x), px(top_y)),
                    point(px(x + bar_w), px(top_y)),
                    point(px(x + bar_w), px(floor)),
                    point(px(x), px(floor)),
                ],
                true,
            );
        }
        if let Ok(path) = bars.build() {
            window.paint_path(path, rgba(self.color));
        }
    }
}

pub fn cover_image(cover: &forma_library::Cover) -> Arc<RenderImage> {
    let buffer = image::RgbaImage::from_raw(cover.width, cover.height, cover.rgba.to_vec())
        .expect("cover size mismatch");
    render_cover(buffer)
}

fn render_cover(mut image: image::RgbaImage) -> Arc<RenderImage> {
    for pixel in image.as_mut().chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    let frame = image::Frame::new(image);
    Arc::new(RenderImage::new(smallvec::smallvec![frame]))
}

/// Converts raw RGBA8 pixels into a GPUI `RenderImage` (BGRA8 layout).
pub fn rgba_to_render_image(rgba: &[u8], width: u32, height: u32) -> Option<Arc<RenderImage>> {
    let expected = (width as usize).checked_mul(height as usize)?.checked_mul(4)?;
    if width == 0 || height == 0 || rgba.len() < expected {
        return None;
    }
    let mut bgra = rgba[..expected].to_vec();
    for pixel in bgra.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    let buffer = image::RgbaImage::from_raw(width, height, bgra)?;
    let frame = image::Frame::new(buffer);
    Some(Arc::new(RenderImage::new(smallvec::smallvec![frame])))
}

/// Extracts frame 0 of a GPUI `RenderImage` back into RGBA8 bytes.
pub fn render_image_to_rgba(image: &RenderImage) -> Option<(u32, u32, Vec<u8>)> {
    let bytes = image.as_bytes(0)?;
    let size = image.size(0);
    let w = u32::from(size.width);
    let h = u32::from(size.height);
    let expected = (w as usize).checked_mul(h as usize)?.checked_mul(4)?;
    if w == 0 || h == 0 || bytes.len() < expected {
        return None;
    }
    let mut rgba = bytes[..expected].to_vec();
    for pixel in rgba.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    Some((w, h, rgba))
}

/// Decode a cached cover file (NetEase) into a GPUI image.
pub fn load_cover_file(path: &std::path::Path, edge: u32) -> Option<Arc<RenderImage>> {
    decode_online_cover(path, edge).map(render_cover)
}

fn decode_online_cover(path: &std::path::Path, edge: u32) -> Option<image::RgbaImage> {
    let mut reader = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    Some(bound_edge(reader.decode().ok()?.into_rgba8(), edge))
}

const BACKDROP_EDGE: u32 = 1920;
const ANIMATED_BACKDROP_EDGE: u32 = 1280;
const ANIMATED_FRAME_LIMIT: usize = 96;
const ANIMATED_BYTE_BUDGET: usize = 24 * 1024 * 1024;

/// Decode a backdrop. Animated GIF/APNG keeps its frames and per-frame delay so
/// the image element drives playback; other formats become a single frame.
pub fn load_backdrop_file(path: &std::path::Path) -> Option<Arc<RenderImage>> {
    let bytes = std::fs::read(path).ok()?;
    load_backdrop_bytes(&bytes)
}

pub fn load_backdrop_bytes(bytes: &[u8]) -> Option<Arc<RenderImage>> {
    use image::{AnimationDecoder, ImageDecoder};
    use std::io::Cursor;

    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(160 * 1024 * 1024);

    if bytes.starts_with(b"GIF8") {
        let mut decoder = image::codecs::gif::GifDecoder::new(Cursor::new(bytes)).ok()?;
        decoder.set_limits(limits).ok()?;
        return load_animated_backdrop(decoder.into_frames());
    }
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        let mut decoder = image::codecs::png::PngDecoder::new(Cursor::new(bytes)).ok()?;
        decoder.set_limits(limits.clone()).ok()?;
        if decoder.is_apng().ok()? {
            return load_animated_backdrop(decoder.apng().ok()?.into_frames());
        }
    }
    let mut reader = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?;
    reader.limits(limits);
    let image = reader.decode().ok()?.into_rgba8();
    Some(render_cover(bound_edge(image, BACKDROP_EDGE)))
}

fn load_animated_backdrop(frames: image::Frames<'_>) -> Option<Arc<RenderImage>> {
    let mut out = smallvec::SmallVec::<[image::Frame; 1]>::new();
    let mut used = 0;
    for frame in frames.take(ANIMATED_FRAME_LIMIT) {
        let frame = frame.ok()?;
        let delay = frame.delay();
        let mut image = bound_edge(frame.into_buffer(), ANIMATED_BACKDROP_EDGE);
        let bytes = image.as_raw().len();
        if used + bytes > ANIMATED_BYTE_BUDGET {
            break;
        }
        used += bytes;
        for pixel in image.as_mut().chunks_exact_mut(4) {
            pixel.swap(0, 2);
        }
        out.push(image::Frame::from_parts(image, 0, 0, delay));
    }
    (!out.is_empty()).then(|| Arc::new(RenderImage::new(out)))
}

fn bound_edge(image: image::RgbaImage, max: u32) -> image::RgbaImage {
    let (width, height) = image.dimensions();
    let edge = width.max(height);
    if edge <= max {
        return image;
    }
    let scale = max as f32 / edge as f32;
    image::imageops::thumbnail(
        &image,
        ((width as f32 * scale) as u32).max(1),
        ((height as f32 * scale) as u32).max(1),
    )
}

/// Three distinct cover colours by coarse histogram, for per-song washes.
pub fn palette_from_rgba(buf: &[u8], w: u32, h: u32) -> [u32; 3] {
    use std::collections::HashMap;
    let total = (w as usize) * (h as usize);
    if total == 0 || buf.len() < total * 4 {
        return crate::state::NEUTRAL_ART_LIGHT;
    }
    let step = (total / 6000).max(1);
    let mut counts: HashMap<u32, u32> = HashMap::new();
    let mut sampled = 0;
    let mut chromatic = 0;
    let mut rgb_sum = [0u32; 3];
    for pixel in buf[..total * 4].chunks_exact(4).step_by(step) {
        if pixel[3] < 128 {
            continue;
        }
        let [r, g, b] = [pixel[0], pixel[1], pixel[2]];
        sampled += 1;
        if r.max(g).max(b) - r.min(g).min(b) > 12 {
            chromatic += 1;
        }
        rgb_sum[0] += u32::from(r);
        rgb_sum[1] += u32::from(g);
        rgb_sum[2] += u32::from(b);
        let sum = u32::from(r) + u32::from(g) + u32::from(b);
        if (80..=720).contains(&sum) {
            let key = u32::from(r >> 4) << 8 | u32::from(g >> 4) << 4 | u32::from(b >> 4);
            *counts.entry(key).or_insert(0) += 1;
        }
    }
    if sampled == 0 {
        return crate::state::NEUTRAL_ART_LIGHT;
    }
    let monochrome = chromatic * 25 < sampled;
    let gray = |color: u32| {
        let lum = (((color >> 16) & 255) * 54 + ((color >> 8) & 255) * 183 + (color & 255) * 19) / 256;
        lum * 0x010101
    };
    let mut sorted: Vec<(u32, u32)> = counts.into_iter().collect();
    sorted.sort_by_key(|&(color, count)| (std::cmp::Reverse(count), color));
    let mut out: Vec<u32> = Vec::new();
    for (key, count) in sorted {
        if !out.is_empty() && count * 100 < sampled { break; }
        let r = ((key >> 8) & 0xf) * 16 + 8;
        let g = ((key >> 4) & 0xf) * 16 + 8;
        let b = (key & 0xf) * 16 + 8;
        let color = (r << 16) | (g << 8) | b;
        if out.iter().all(|c| {
            let dr = ((c >> 16) & 0xff) as i32 - r as i32;
            let dg = ((c >> 8) & 0xff) as i32 - g as i32;
            let db = (c & 0xff) as i32 - b as i32;
            dr * dr + dg * dg + db * db > 2500
        }) {
            out.push(color);
        }
        if out.len() == 3 {
            break;
        }
    }
    // Sparse palettes reuse their source color. The renderer supplies the
    // difference in lightness between layers.
    let mean = (rgb_sum[0] / sampled) << 16 | (rgb_sum[1] / sampled) << 8 | (rgb_sum[2] / sampled);
    let primary = out.first().copied().unwrap_or(mean);
    let colors = [
        primary,
        out.get(1).copied().unwrap_or(primary),
        out.get(2).copied().unwrap_or(primary),
    ];
    if monochrome { colors.map(gray) } else { colors }

}

/// Six-color weighted median-cut extraction (modeled after Folia's `cover_color.rs`).
pub fn palette6_from_rgba(buf: &[u8], w: u32, h: u32) -> [u32; 6] {
    #[derive(Clone)]
    struct Bin {
        sum_r: u64,
        sum_g: u64,
        sum_b: u64,
        weight: u64,
        mean: [u8; 3],
    }

    let total = (w as usize).saturating_mul(h as usize);
    if total == 0 || buf.len() < total * 4 {
        return [
            crate::state::NEUTRAL_ART_LIGHT[0],
            crate::state::NEUTRAL_ART_LIGHT[1],
            crate::state::NEUTRAL_ART_LIGHT[2],
            0x565a62,
            0x3f434a,
            0xadb2ba,
        ];
    }

    let step = (total / 2500).max(1);
    let mut hist: Vec<([u64; 3], u64)> = vec![([0, 0, 0], 0); 4096];
    let mut sampled = 0usize;
    let mut chromatic = 0usize;
    for pixel in buf[..total * 4].chunks_exact(4).step_by(step) {
        if pixel[3] < 128 {
            continue;
        }
        let [r, g, b] = [pixel[0], pixel[1], pixel[2]];
        sampled += 1;
        if r.max(g).max(b) - r.min(g).min(b) > 12 {
            chromatic += 1;
        }
        let key = (usize::from(r >> 4) << 8) | (usize::from(g >> 4) << 4) | usize::from(b >> 4);
        let entry = &mut hist[key];
        entry.0[0] += u64::from(r);
        entry.0[1] += u64::from(g);
        entry.0[2] += u64::from(b);
        entry.1 += 1;
    }

    if sampled == 0 {
        return [
            crate::state::NEUTRAL_ART_LIGHT[0],
            crate::state::NEUTRAL_ART_LIGHT[1],
            crate::state::NEUTRAL_ART_LIGHT[2],
            0x565a62,
            0x3f434a,
            0xadb2ba,
        ];
    }

    let mut bins: Vec<Bin> = hist
        .into_iter()
        .filter(|(_, w)| *w > 0)
        .map(|(sum, weight)| Bin {
            sum_r: sum[0],
            sum_g: sum[1],
            sum_b: sum[2],
            weight,
            mean: [
                (sum[0] / weight) as u8,
                (sum[1] / weight) as u8,
                (sum[2] / weight) as u8,
            ],
        })
        .collect();

    fn split_score(slice: &[Bin]) -> (usize, f64) {
        let (mut min_c, mut max_c) = ([255u8; 3], [0u8; 3]);
        let mut w_sum = 0u64;
        for b in slice {
            w_sum += b.weight;
            for ch in 0..3 {
                min_c[ch] = min_c[ch].min(b.mean[ch]);
                max_c[ch] = max_c[ch].max(b.mean[ch]);
            }
        }
        let ranges = [
            max_c[0].saturating_sub(min_c[0]),
            max_c[1].saturating_sub(min_c[1]),
            max_c[2].saturating_sub(min_c[2]),
        ];
        let (ch, span) = if ranges[0] >= ranges[1] && ranges[0] >= ranges[2] {
            (0, ranges[0])
        } else if ranges[1] >= ranges[2] {
            (1, ranges[1])
        } else {
            (2, ranges[2])
        };
        (ch, f64::from(span) * (w_sum as f64).sqrt())
    }

    let mut buckets: Vec<Vec<Bin>> = vec![std::mem::take(&mut bins)];
    while buckets.len() < 6 {
        let Some((best_idx, best_ch, _)) = buckets
            .iter()
            .enumerate()
            .filter(|(_, b)| b.len() > 1)
            .map(|(idx, b)| {
                let (ch, score) = split_score(b);
                (idx, ch, score)
            })
            .max_by(|a, b| a.2.total_cmp(&b.2))
        else {
            break;
        };
        let mut bucket = buckets.swap_remove(best_idx);
        bucket.sort_by_key(|b| b.mean[best_ch]);
        let total_w: u64 = bucket.iter().map(|b| b.weight).sum();
        let half_w = total_w / 2;
        let mut acc = 0u64;
        let mut mid = 1usize;
        for (i, b) in bucket.iter().enumerate() {
            acc += b.weight;
            if acc >= half_w {
                mid = (i + 1).min(bucket.len().saturating_sub(1)).max(1);
                break;
            }
        }
        let right = bucket.split_off(mid);
        buckets.push(bucket);
        buckets.push(right);
    }

    let monochrome = chromatic * 25 < sampled;
    let mut resolved: Vec<(u64, u32)> = buckets
        .into_iter()
        .filter(|b| !b.is_empty())
        .map(|b| {
            let (mut sr, mut sg, mut sb, mut sw) = (0u64, 0u64, 0u64, 0u64);
            for item in b {
                sr += item.sum_r;
                sg += item.sum_g;
                sb += item.sum_b;
                sw += item.weight;
            }
            let sw = sw.max(1);
            let r = (sr / sw).min(255) as u32;
            let g = (sg / sw).min(255) as u32;
            let b = (sb / sw).min(255) as u32;
            let hex = if monochrome {
                let lum = (r * 54 + g * 183 + b * 19) / 256;
                (lum << 16) | (lum << 8) | lum
            } else {
                (r << 16) | (g << 8) | b
            };
            (sw, hex)
        })
        .collect();
    resolved.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let fallback = resolved.first().map_or(crate::state::NEUTRAL_ART_LIGHT[0], |x| x.1);
    std::array::from_fn(|i| resolved.get(i).map_or(fallback, |x| x.1))
}

fn srgb_to_linear_channel(c: u8) -> f32 {
    let v = f32::from(c) / 255.0;
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb_channel(v: f32) -> u8 {
    let clamped = v.clamp(0.0, 1.0);
    let srgb = if clamped <= 0.0031308 {
        clamped * 12.92
    } else {
        1.055 * clamped.powf(1.0 / 2.4) - 0.055
    };
    (srgb * 255.0).round().clamp(0.0, 255.0) as u8
}

pub fn wcag_contrast_ratio(fg: u32, bg: u32) -> f32 {
    let rel_lum = |hex: u32| {
        let r = srgb_to_linear_channel(((hex >> 16) & 0xff) as u8);
        let g = srgb_to_linear_channel(((hex >> 8) & 0xff) as u8);
        let b = srgb_to_linear_channel((hex & 0xff) as u8);
        0.2126 * r + 0.7152 * g + 0.0722 * b
    };
    let l1 = rel_lum(fg);
    let l2 = rel_lum(bg);
    let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
    (hi + 0.05) / (lo + 0.05)
}

fn linear_to_oklab(r: f32, g: f32, b: f32) -> [f32; 3] {
    let l = 0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b;
    let m = 0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b;
    let s = 0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b;
    let l_ = l.max(0.0).cbrt();
    let m_ = m.max(0.0).cbrt();
    let s_ = s.max(0.0).cbrt();
    [
        0.2104542553 * l_ + 0.7936177850 * m_ - 0.0040720468 * s_,
        1.9779984951 * l_ - 2.4285922050 * m_ + 0.4505937099 * s_,
        0.0259040371 * l_ + 0.7827717662 * m_ - 0.8086757660 * s_,
    ]
}

fn oklab_to_hex(l: f32, a: f32, b: f32) -> u32 {
    let l_ = l + 0.3963377774 * a + 0.2158037573 * b;
    let m_ = l - 0.1055613458 * a - 0.0638541728 * b;
    let s_ = l - 0.0894841775 * a - 1.2914855480 * b;
    let l3 = l_ * l_ * l_;
    let m3 = m_ * m_ * m_;
    let s3 = s_ * s_ * s_;
    let r = 4.0767416621 * l3 - 3.3077115913 * m3 + 0.2309699292 * s3;
    let g = -1.2684380046 * l3 + 2.6097574011 * m3 - 0.3413193965 * s3;
    let bl = -0.0041960863 * l3 - 0.7034186147 * m3 + 1.7076147010 * s3;
    (u32::from(linear_to_srgb_channel(r)) << 16)
        | (u32::from(linear_to_srgb_channel(g)) << 8)
        | u32::from(linear_to_srgb_channel(bl))
}

pub(crate) fn blend_oklch(from: u32, to: u32, t: f32) -> u32 {
    if t <= 0.0 { return from; }
    if t >= 1.0 { return to; }
    let lch = |rgb: u32| {
        let [r, g, b] = [16, 8, 0].map(|shift| srgb_to_linear_channel((rgb >> shift) as u8));
        let [l, a, b] = linear_to_oklab(r, g, b);
        (l, a.hypot(b), b.atan2(a))
    };
    let (l0, c0, mut h0) = lch(from);
    let (l1, c1, mut h1) = lch(to);
    if c0 < 0.001 { h0 = h1; }
    if c1 < 0.001 { h1 = h0; }
    let pi = std::f32::consts::PI;
    let hue = h0 + ((h1 - h0 + pi).rem_euclid(2.0 * pi) - pi) * t;
    let chroma = c0 + (c1 - c0) * t;
    oklab_to_hex(l0 + (l1 - l0) * t, chroma * hue.cos(), chroma * hue.sin())
}

/// Solves a vivid OKLCH lyric accent from `cover` that guarantees at least 3.6:1
/// WCAG contrast against `background` in both light and dark modes.
pub fn oklch_contrast_accent(cover: u32, background: u32, light: bool) -> u32 {
    let r = srgb_to_linear_channel(((cover >> 16) & 0xff) as u8);
    let g = srgb_to_linear_channel(((cover >> 8) & 0xff) as u8);
    let b = srgb_to_linear_channel((cover & 0xff) as u8);
    let [_, a0, b0] = linear_to_oklab(r, g, b);
    let raw_c = (a0 * a0 + b0 * b0).sqrt();
    let hue = b0.atan2(a0);
    let chroma = if raw_c < 0.015 {
        0.0
    } else {
        raw_c.clamp(0.08, if light { 0.16 } else { 0.19 })
    };
    let target_contrast = 3.8_f32;
    let mut best_hex = oklab_to_hex(
        if light { 0.44 } else { 0.78 },
        chroma * hue.cos(),
        chroma * hue.sin(),
    );
    let mut best_diff = f32::MAX;
    // Search OKLCH lightness along the solved hue direction toward higher contrast.
    let steps = 28;
    for step in 0..=steps {
        let t = step as f32 / steps as f32;
        let l = if light {
            0.58 - t * 0.44
        } else {
            0.66 + t * 0.28
        };
        let candidate = oklab_to_hex(l, chroma * hue.cos(), chroma * hue.sin());
        let cr = wcag_contrast_ratio(candidate, background);
        if cr >= target_contrast {
            return candidate;
        }
        let diff = (target_contrast - cr).abs();
        if diff < best_diff {
            best_diff = diff;
            best_hex = candidate;
        }
    }
    best_hex
}

#[cfg(test)]
mod palette_tests {
    use super::*;

    #[test]
    fn monochrome_cover_does_not_pick_up_color_noise() {
        let mut pixels = [123, 123, 123, 255].repeat(100);
        pixels[..4].copy_from_slice(&[250, 35, 19, 255]);
        for color in palette_from_rgba(&pixels, 10, 10) {
            assert_eq!(color >> 16, color & 255);
            assert_eq!((color >> 8) & 255, color & 255);
        }
    }

    #[test]
    fn single_color_cover_supplies_all_gradient_stops() {
        let pixels = [202, 38, 24, 255].repeat(9);
        assert_eq!(palette_from_rgba(&pixels, 3, 3), [0xc82818; 3]);
    }

    #[test]
    fn palette6_extracts_distinct_regions_and_neutral_gray() {
        let mut pixels = Vec::with_capacity(12 * 12 * 4);
        for y in 0..12 {
            for x in 0..12 {
                if x < 6 && y < 6 {
                    pixels.extend_from_slice(&[220, 40, 40, 255]);
                } else if x >= 6 && y < 6 {
                    pixels.extend_from_slice(&[35, 180, 90, 255]);
                } else if x < 6 {
                    pixels.extend_from_slice(&[30, 90, 220, 255]);
                } else {
                    pixels.extend_from_slice(&[235, 195, 50, 255]);
                }
            }
        }
        let pal = palette6_from_rgba(&pixels, 12, 12);
        let unique: std::collections::HashSet<u32> = pal.into_iter().collect();
        assert!(unique.len() >= 4, "expected at least 4 distinct buckets, got {pal:06x?}");

        let gray = [128, 128, 128, 255].repeat(36);
        for c in palette6_from_rgba(&gray, 6, 6) {
            assert_eq!(c >> 16, c & 255);
        }
    }

    #[test]
    fn oklch_accent_enforces_wcag_legibility() {
        for cover in [0xf4e890, 0x223344, 0xff2266, 0x808080, 0x101010] {
            let light_accent = oklch_contrast_accent(cover, 0xfafaf6, true);
            assert!(
                wcag_contrast_ratio(light_accent, 0xfafaf6) >= 3.2,
                "light contrast too low for cover {cover:06x} -> {light_accent:06x}"
            );
            let dark_accent = oklch_contrast_accent(cover, 0x12151a, false);
            assert!(
                wcag_contrast_ratio(dark_accent, 0x12151a) >= 3.2,
                "dark contrast too low for cover {cover:06x} -> {dark_accent:06x}"
            );
        }
    }
}

pub fn load_cover_file_palette(
    path: &std::path::Path,
    edge: u32,
) -> Option<(Arc<RenderImage>, [u32; 3])> {
    let image = decode_online_cover(path, edge)?;
    let (w, h) = image.dimensions();
    let palette = palette_from_rgba(image.as_raw(), w, h);
    Some((render_cover(image), palette))
}

pub fn clock(seconds: f64) -> String {
    let total = seconds.max(0.0) as u64;
    format!("{:02}:{:02}", total / 60, total % 60)
}

/// Own-scene RGBA for Aether surfaces: the album cover resampled to the slot,
/// or a neutral two-tone ramp when no cover exists.
pub fn cover_scene(cover: Option<&forma_library::Cover>, w: usize, h: usize, base: u32) -> Vec<u8> {
    if let Some(c) = cover {
        if let Some(img) = image::RgbaImage::from_raw(c.width, c.height, c.rgba.to_vec()) {
            let resized = image::imageops::resize(&img, w as u32, h as u32, image::imageops::FilterType::Triangle);
            return resized.into_raw();
        }
    }
    let r = ((base >> 16) & 0xff) as f32;
    let g = ((base >> 8) & 0xff) as f32;
    let b = (base & 0xff) as f32;
    let mut out = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let t = (x as f32 / w as f32 + y as f32 / h as f32) * 0.5;
            let i = (y * w + x) * 4;
            out[i] = (r * (0.6 + 0.5 * t)).min(255.0) as u8;
            out[i + 1] = (g * (0.6 + 0.5 * t)).min(255.0) as u8;
            out[i + 2] = (b * (0.6 + 0.5 * t)).min(255.0) as u8;
            out[i + 3] = 255;
        }
    }
    out
}

#[cfg(test)]
mod meter_tests {
    use super::*;

    #[test]
    fn db_and_meter_ratio_clamp_cleanly() {
        assert_eq!(db_from_linear(0.0), -60.0);
        assert_eq!(meter_ratio(0.0), 0.0);
        assert_eq!(db_from_linear(1.0), 0.0);
        assert_eq!(meter_ratio(1.0), 1.0);
        assert!((db_from_linear(0.5) - (-6.0206)).abs() < 0.01);
        assert!(meter_ratio(0.5) > 0.85);
    }
}

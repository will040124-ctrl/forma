//! Forma A artwork in 24-unit local coordinates. Shared by the compact
//! transport, full player and library. Matching Bézier segments keep the
//! two halves of the play symbol continuous through an interrupted pause.
use super::VectorPen;
use gpui::{point, px};

pub(super) fn play(pen: &mut VectorPen, mix: f32) {
    let (x, y, s) = (pen.ox, pen.oy, pen.s);
    let t = mix.clamp(0., 1.);
    let p = |ax: f32, ay: f32, bx: f32, by: f32| {
        point(
            px(x + (ax + (bx - ax) * t) * s),
            px(y + (ay + (by - ay) * t) * s),
        )
    };
    pen.has_fill = true;
    let path = &mut pen.fill;
    path.move_to(p(4.68, 6.25, 5.1, 6.05));
    path.cubic_bezier_to(
        p(8.71, 3.57, 8.01, 3.17),
        p(4.68, 3.43, 5.1, 3.8),
        p(6.25, 2.33, 6.3, 3.17),
    );
    path.curve_to(p(11.5, 5.14, 10.1, 3.97), p(10.105, 4.355, 9.39, 3.17));
    path.cubic_bezier_to(
        p(5.93, 20.42, 8.74, 20.32),
        p(8.03, 9.5, 8.28, 8.3),
        p(9.83, 15.62, 10.81, 16.49),
    );
    path.curve_to(p(4.993, 19.478, 7.22, 20.83), p(5.305, 20.145, 8.2, 20.83));
    path.cubic_bezier_to(
        p(4.68, 17.75, 5.1, 18.61),
        p(4.784, 19.033, 5.74, 20.83),
        p(4.68, 18.457, 5.1, 19.93),
    );
    path.close();
    path.move_to(p(13.24, 6.13, 15.26, 3.68));
    path.curve_to(p(15.41, 7.37, 16.78, 3.17), p(14.325, 6.75, 15.8, 3.17));
    path.cubic_bezier_to(
        p(17.58, 8.61, 18.9, 5.39),
        p(16.133, 7.783, 18.26, 3.17),
        p(16.856, 8.197, 18.9, 4.07),
    );
    path.line_to(p(19.75, 9.85, 18.9, 9.85));
    path.cubic_bezier_to(
        p(19.75, 14.15, 18.9, 14.15),
        p(22.05, 11.16, 18.9, 11.16),
        p(22.05, 12.84, 18.9, 12.84),
    );
    path.line_to(p(11.278, 18.974, 18.9, 17.95));
    path.cubic_bezier_to(
        p(9.16, 20.18, 15.99, 20.83),
        p(10.572, 19.376, 18.9, 20.2),
        p(9.866, 19.778, 17.7, 20.83),
    );
    path.curve_to(p(7.81, 20.76, 13.9, 20.03), p(8.49, 20.61, 14.61, 20.83));
    path.cubic_bezier_to(
        p(13.24, 6.13, 15.26, 3.68),
        p(11.33, 16.48, 15.72, 15.7),
        p(9.9, 10.01, 13.19, 7.51),
    );
    path.close();
}

pub(super) fn next(pen: &mut VectorPen, reverse: bool) {
    let (x, y, s) = (pen.ox, pen.oy, pen.s);
    let p = |u: f32, v: f32| {
        point(
            px(x + (if reverse { 24. - u } else { u }) * s),
            px(y + v * s),
        )
    };
    pen.has_fill = true;
    let path = &mut pen.fill;
    // A softer, constant-radius heel and a clear gap before the stop.
    path.move_to(p(3.28, 6.46));
    path.cubic_bezier_to(p(6.47, 4.64), p(3.28, 4.59), p(4.86, 3.64));
    path.line_to(p(14.95, 9.98));
    path.cubic_bezier_to(p(14.95, 14.02), p(16.74, 11.10), p(16.74, 12.90));
    path.line_to(p(6.47, 19.36));
    path.cubic_bezier_to(p(3.28, 17.54), p(4.86, 20.36), p(3.28, 19.41));
    path.cubic_bezier_to(p(3.28, 6.46), p(3.53, 13.95), p(3.53, 10.05));
    path.close();
    pen.fill_rounded_rect(if reverse { 2.73 } else { 18.37 }, 4.22, 2.9, 15.56, 1.45);
}

pub(super) fn volume(pen: &mut VectorPen, level: f32, mute: f32) {
    let (x, y, s) = (pen.ox, pen.oy, pen.s);
    let p = |u: f32, v: f32| point(px(x + u * s), px(y + v * s));
    // Separate the coil from the horn with a real cut. Both surfaces pick
    // up the same bevel as the two pieces of the neighbouring transport keys.
    pen.has_fill = true;
    let path = &mut pen.fill;
    path.move_to(p(5.42, 8.03));
    path.line_to(p(5.42, 15.97));
    path.cubic_bezier_to(p(1.94, 13.32), p(2.64, 15.97), p(1.94, 15.44));
    path.line_to(p(1.94, 10.68));
    path.cubic_bezier_to(p(5.42, 8.03), p(1.94, 8.56), p(2.64, 8.03));
    path.close();
    path.move_to(p(6.96, 7.66));
    path.cubic_bezier_to(p(11.14, 4.3), p(8.56, 6.98), p(9.81, 5.07));
    path.cubic_bezier_to(p(12.88, 5.35), p(12.2, 3.68), p(13.08, 4.18));
    path.cubic_bezier_to(p(12.88, 18.65), p(12.1, 9.54), p(12.1, 14.46));
    path.cubic_bezier_to(p(11.14, 19.7), p(13.08, 19.82), p(12.2, 20.32));
    path.cubic_bezier_to(p(6.96, 16.34), p(9.81, 18.93), p(8.56, 17.02));
    path.close();

    // The small wave opens into two at higher levels. Each cubic straightens
    // into one arm of the cross so a reversing mute never flashes a dot.
    let unit = |v: f32| if v.is_finite() { v.clamp(0., 1.) } else { 0. };
    let level = unit(level);
    let t = unit(mute);
    // Grow the outer wave in height at a fixed separation. Sliding two
    // strokes across one another creates a heavy blob around half volume.
    let opening = unit((level - 0.55) / 0.25);
    let opening = opening * opening * (3. - 2. * opening);
    let inner_x = 16.15 - 0.90 * opening;
    let inner_h = 2.55 + 2.08 * level - 1.44 * opening;
    let wave = |pen: &mut VectorPen, x: f32, h: f32, sign: f32| {
        let at = |u: f32, v: f32, k: f32| (u + t * (18.28 + sign * k - u), 12. + v + t * (k - v));
        let bend = x + 0.65 * h;
        pen.stroke_cubic(
            at(x, -h, -2.8),
            at(bend, -0.53 * h, -0.94),
            at(bend, 0.53 * h, 0.94),
            at(x, h, 2.8),
        );
    };
    wave(pen, inner_x, inner_h, 1.);
    if opening > 0. || t > 0. {
        // Keep a real arc at the threshold. A stroke shorter than its two
        // round caps would rasterize as an isolated dot at 16 px.
        let outer_h = 3.9 + (1.3 + 1.14 * level) * opening;
        let outer_x = inner_x + 3.52 - 0.13 * opening;
        // Begin a mute from a single wave by splitting that exact contour.
        let h = if opening > 0. { outer_h } else { inner_h };
        wave(pen, if opening > 0. { outer_x } else { inner_x }, h, -1.);
    }
}

#[test]
fn speaker_and_wave_survive_the_entire_mute_travel_at_small_sizes() {
    use gpui::{Bounds, ContentMask, PaintedPath, rgb, size};

    for edge in [12., 15., 20.] {
        let mask = ContentMask {
            bounds: Bounds::new(point(px(0.), px(0.)), size(px(edge), px(edge))),
        };
        for level in [0., 0.35, 0.52, 0.8, 1.] {
            for frame in 0..=16 {
                let mut pen = VectorPen::new(0., 0., edge);
                volume(&mut pen, level, frame as f32 / 16.);
                let [Some(body), Some(wave)] = pen.paths() else {
                    panic!("incomplete speaker at level {level}, frame {frame}");
                };
                for scale in [1., 1.25, 1.5, 2.] {
                    let bounds = |path| {
                        let ink = PaintedPath::new(path, scale, mask, rgb(0).into());
                        assert!(ink.tile_count() > 0);
                        ink.bounds()
                    };
                    let housing = bounds(body.clone());
                    let signal = bounds(wave.clone());
                    let side = scale * edge;
                    assert!(housing.size.height.0 > side * 0.6);
                    assert!(signal.size.height.0 > side * 0.24);
                    assert!(signal.left().0 > side * 0.49);
                    assert!(signal.right().0 < side + 1.);
                }
            }
        }
    }
}

pub(super) fn lyrics(pen: &mut VectorPen) {
    // A pair of cast opening quotes. Their tapered necks stay open at 14 px.
    for offset in [0., 9.65] {
        let p = |u: f32, v: f32| point(px(pen.ox + (offset + u) * pen.s), px(pen.oy + v * pen.s));
        pen.has_fill = true;
        let path = &mut pen.fill;
        path.move_to(p(10.93, 6.35));
        path.cubic_bezier_to(p(6.81, 11.82), p(8.28, 8.01), p(7.22, 9.46));
        path.cubic_bezier_to(p(10.61, 15.43), p(9.17, 11.71), p(10.61, 13.17));
        path.cubic_bezier_to(p(6.92, 19.08), p(10.61, 17.51), p(9.02, 19.08));
        path.cubic_bezier_to(p(3.12, 14.85), p(4.66, 19.08), p(3.12, 17.42));
        path.cubic_bezier_to(p(9.84, 4.68), p(3.12, 10.27), p(5.75, 6.94));
        path.cubic_bezier_to(p(10.93, 6.35), p(10.95, 4.04), p(11.93, 5.66));
        path.close();
    }
}

pub(super) fn queue(pen: &mut VectorPen) {
    pen.stroke_line(3.34, 5.52, 20.29, 5.52);
    pen.stroke_line(3.34, 12.00, 9.65, 12.00);
    pen.stroke_line(3.34, 18.48, 9.65, 18.48);
    pen.has_fill = true;
    VectorPen::add_rounded_polygon_to(
        &mut pen.fill,
        pen.ox,
        pen.oy,
        pen.s,
        &[(13.73, 9.81), (22.95, 15.62), (13.73, 21.43)],
        1.86,
    );
}

pub(super) fn shuffle(pen: &mut VectorPen, pulse: f32) {
    // Interrupt only the lower ribbon at the crossing. The gap is still visible
    // after rasterisation and the arrowheads retain their area through a pulse.
    let tip = 20.62 + 0.92 * pulse;
    let bend = 0.85 * pulse;
    pen.stroke_cubic(
        (3.3, 6.38),
        (11.26 + bend, 6.38),
        (11.43 + bend, 17.62),
        (tip, 17.62),
    );
    pen.stroke_cubic(
        (3.3, 17.62),
        (5.98, 17.62),
        (7.75, 16.6),
        (9.35 + bend, 14.76),
    );
    pen.stroke_cubic(
        (14.09 + bend, 9.15),
        (15.79 + bend, 7.29),
        (17.39 + bend, 6.38),
        (tip, 6.38),
    );
    for y in [6.38, 17.62] {
        pen.stroke_polyline(
            &[(tip - 3.05, y - 2.96), (tip, y), (tip - 3.05, y + 2.96)],
            false,
        );
    }
}

pub(super) fn repeat(pen: &mut VectorPen, one: bool, pulse: f32) {
    // Mirrored bends share one continuous path on either side of the counter.
    for sign in [1., -1.] {
        let p = |x, y| {
            point(
                px(pen.ox + (12. + sign * (x - 12.)) * pen.s),
                px(pen.oy + (12. + sign * (y - 12.)) * pen.s),
            )
        };
        let tip = 19.65 + 0.88 * pulse;
        pen.has_stroke = true;
        let path = &mut pen.stroke;
        path.move_to(p(3.58, 12.25 - 1.46 * pulse));
        path.line_to(p(3.58, 10.68));
        path.cubic_bezier_to(p(8.12, 6.14), p(3.58, 7.97), p(5.41, 6.14));
        path.line_to(p(tip, 6.14));
        path.move_to(p(tip - 3.03, 3.21));
        path.line_to(p(tip, 6.14));
        path.line_to(p(tip - 3.03, 9.07));
    }
    if one {
        pen.stroke_polyline(&[(10.64, 10.86), (12.53, 9.42), (12.53, 14.72)], false);
    }
}

pub(super) fn corners(pen: &mut VectorPen, mix: f32) {
    // Each arm rotates rigidly. Linear interpolation would make the corners
    // disappear at half travel.
    let (sin, cos) = (std::f32::consts::PI * mix).sin_cos();
    for dx in [-1., 1.] {
        for dy in [-1., 1.] {
            let point = |u, v| {
                (
                    12. + dx * (5.94 + u * cos - v * sin),
                    12. + dy * (5.94 + u * sin + v * cos),
                )
            };
            let b = 2.52;
            let (ax, ay) = point(-b, b);
            let (bx, by) = point(1.38, b);
            let (cx, cy) = point(b, b);
            let (dx, dy) = point(b, 1.38);
            let (ex, ey) = point(b, -b);
            pen.stroke_line(ax, ay, bx, by);
            pen.stroke_quad((bx, by), (cx, cy), (dx, dy));
            pen.stroke_line(dx, dy, ex, ey);
        }
    }
}

pub(super) fn mini(pen: &mut VectorPen) {
    let (x, y, s) = (pen.ox, pen.oy, pen.s);
    let p = |u: f32, v: f32| point(px(x + u * s), px(y + v * s));
    pen.has_stroke = true;
    let path = &mut pen.stroke;
    path.move_to(p(2.29, 14.));
    path.line_to(p(2.29, 7.66));
    path.curve_to(p(6.42, 3.47), p(2.29, 3.47));
    path.line_to(p(15.86, 3.47));
    path.move_to(p(7.27, 12.94));
    path.curve_to(p(11.08, 9.13), p(7.27, 9.13));
    path.line_to(p(18.23, 9.13));
    path.curve_to(p(22.04, 12.94), p(22.04, 9.13));
    path.line_to(p(22.04, 16.89));
    path.curve_to(p(18.23, 20.7), p(22.04, 20.7));
    path.line_to(p(11.08, 20.7));
    path.curve_to(p(7.27, 16.89), p(7.27, 20.7));
    path.close();
    pen.has_fill = true;
    let path = &mut pen.fill;
    path.move_to(p(12.764, 12.772));
    path.curve_to(p(13.744, 12.147), p(12.739, 11.623));
    path.line_to(p(17.403, 14.327));
    path.curve_to(p(17.403, 15.493), p(18.333, 14.91));
    path.line_to(p(13.744, 17.673));
    path.curve_to(p(12.764, 17.039), p(12.73, 18.206));
    path.curve_to(p(12.764, 12.772), p(13.06, 14.91));
    path.close();
}

pub(super) fn map(pen: &mut VectorPen) {
    let (x, y, s) = (pen.ox, pen.oy, pen.s);
    let p = |u: f32, v: f32| point(px(x + u * s), px(y + v * s));
    pen.has_stroke = true;
    let path = &mut pen.stroke;
    path.move_to(p(8.4, 16.27));
    path.line_to(p(4.27, 19.14));
    path.curve_to(p(2.24, 18.11), p(2.24, 20.23));
    path.line_to(p(2.24, 7.82));
    path.curve_to(p(3.37, 6.09), p(2.24, 6.71));
    path.line_to(p(7.66, 3.53));
    path.curve_to(p(9.35, 3.45), p(8.48, 3.07));
    path.line_to(p(14.64, 5.71));
    path.curve_to(p(16.46, 5.63), p(15.58, 6.1));
    path.line_to(p(20.1, 3.57));
    path.curve_to(p(21.75, 4.68), p(21.75, 2.65));
    path.line_to(p(21.75, 7.61));
    path.move_to(p(8.4, 3.65));
    path.line_to(p(8.4, 16.27));
    pen.has_fill = true;
    let path = &mut pen.fill;
    path.move_to(p(13.21, 16.37));
    path.cubic_bezier_to(p(9.71, 19.27), p(11.14, 16.37), p(9.71, 17.76));
    path.cubic_bezier_to(p(12.08, 20.95), p(9.71, 20.65), p(10.84, 21.16));
    path.cubic_bezier_to(p(15.1, 17.24), p(14.12, 20.56), p(15.1, 19.21));
    path.line_to(p(15.1, 11.72));
    path.cubic_bezier_to(p(20.29, 13.26), p(16.43, 12.82), p(18.56, 13.27));
    path.curve_to(p(20.82, 12.64), p(20.92, 13.21));
    path.line_to(p(20.59, 11.15));
    path.curve_to(p(19.78, 10.65), p(20.48, 10.7));
    path.cubic_bezier_to(p(14.08, 8.5), p(16.55, 10.34), p(15.64, 8.64));
    path.curve_to(p(13.21, 9.5), p(13.21, 8.42));
    path.close();
}

pub(super) fn trash(pen: &mut VectorPen) {
    let (x, y, s) = (pen.ox, pen.oy, pen.s);
    let p = |u: f32, v: f32| point(px(x + u * s), px(y + v * s));
    pen.has_stroke = true;
    let path = &mut pen.stroke;
    path.move_to(p(4.96, 6.85));
    path.line_to(p(5.85, 17.94));
    path.cubic_bezier_to(p(9.9, 21.34), p(6.02, 20.46), p(7.18, 21.34));
    path.line_to(p(14.1, 21.34));
    path.cubic_bezier_to(p(18.15, 17.94), p(16.82, 21.34), p(17.98, 20.46));
    path.line_to(p(19.04, 6.85));
    path.move_to(p(10.03, 10.7));
    path.cubic_bezier_to(p(10.15, 16.88), p(10.03, 12.42), p(10.42, 15.02));
    path.move_to(p(13.85, 10.7));
    path.cubic_bezier_to(p(13.97, 16.88), p(13.58, 12.56), p(13.97, 15.16));
    path.move_to(p(3.11, 6.54));
    path.line_to(p(20.89, 6.54));
    path.move_to(p(7.42, 6.45));
    path.cubic_bezier_to(p(11.15, 2.75), p(8.86, 6.45), p(8.12, 2.75));
    path.line_to(p(12.85, 2.75));
    path.cubic_bezier_to(p(16.58, 6.45), p(15.88, 2.75), p(15.14, 6.45));
}

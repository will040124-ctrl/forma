//! Structures are retained in 3D. The drafting camera, assembly and moving
//! cutting plane are evaluated at playback time, including on a random seek.
use super::*;
#[path = "details.rs"]
mod details;
#[path = "match_cut.rs"]
mod match_cut;
#[path = "structures.rs"]
mod structures;
#[path = "visibility.rs"]
mod visibility;
use match_cut::Guide;
use super::nib::{Clearance, feather};

type Site = [f32; 3];

#[derive(Clone, Copy)]
struct Beam {
    a: Site,
    b: Site,
    over: f32,
    echo: bool,
}

#[derive(Default)]
struct Study {
    // layout, hatch, details, section, cover accent
    lines: [Vec<Beam>; 5],
}

impl Study {
    fn edge(&mut self, pen: usize, a: Site, b: Site) {
        self.lines[pen].push(Beam {
            a,
            b,
            over: 0.,
            echo: false,
        });
    }
    fn beam(&mut self, pen: usize, a: Site, b: Site, over: f32) {
        self.edge(pen, a, b);
        self.lines[0].push(Beam {
            a,
            b,
            over,
            echo: false,
        });
        self.lines[2].push(Beam {
            a,
            b,
            over: 0.,
            echo: true,
        });
    }

    fn slab(&mut self, x: f32, z: f32, w: f32, d: f32, h: f32, t: f32) {
        for y in [h, h - t] {
            self.beam(3, [x, y, z + d], [x, y, z], 0.29);
            self.beam(3, [x, y, z], [x + w, y, z], 0.37);
            self.edge(0, [x, y, z + d], [x + w, y, z + d]);
            self.edge(0, [x + w, y, z + d], [x + w, y, z]);
        }
        for [u, v] in [[x, z], [x + w, z], [x, z + d]] {
            self.edge(3, [u, h, v], [u, h - t, v]);
        }
        for i in 0..29 {
            let v = z + (i as f32 + 0.42) * d / 29.;
            self.edge(1, [x, h - t, v], [x + 0.116, h - t, v + 0.017]);
        }
        self.edge(4, [x, h - t * 0.65, z], [x + w, h - t * 0.65, z]);
    }

    fn facade(&mut self, corner: Site, w: f32, d: f32, height: f32, bays: usize) {
        let [x, y, z] = corner;
        let top = y + height;
        for wing in [true, false] {
            let p = |u: f32, v: f32| {
                if wing {
                    [x, y + v, z + d * u]
                } else {
                    [x + w * u, y + v, z]
                }
            };
            let n = if wing { bays } else { bays - 1 };
            for j in 0..=n {
                let u = j as f32 / n as f32;
                let thick = j == 0 || j == n || j == n / 2;
                if thick {
                    self.beam(3, p(u, -0.008), p(u, height + 0.01), 0.49);
                    self.edge(2, p(u + 0.011, -0.006), p(u + 0.011, height + 0.01));
                } else {
                    self.edge(2, p(u, -0.008), p(u, height + 0.005));
                    self.edge(0, p(u, -0.036), p(u, height + 0.064));
                }
                if j == n {
                    continue;
                }
                // Sparse oblique hatching, denser underneath the overhang.
                let count = if (j + usize::from(wing)) % 3 == 0 {
                    13
                } else {
                    5
                };
                for k in 0..count {
                    let r = (k as f32 + 0.24) / count as f32;
                    let h = if count > 5 {
                        0.19 + 0.21 * r
                    } else {
                        0.66 + 0.23 * r
                    };
                    let lean: f32 = if wing { 0.19 } else { -0.14 };
                    let start = r * (1. - lean.abs()) + lean.max(0.);
                    let end = start - lean * (1. - h);
                    self.edge(
                        1,
                        p(u + start / n as f32, height),
                        p(u + end / n as f32, height * h),
                    );
                    if k < 4 && count > 5 {
                        self.edge(
                            2,
                            p(u + (k as f32 * 0.041) / n as f32, height * 0.93),
                            p(u + 0.012, height * (0.63 + 0.061 * k as f32)),
                        );
                    }
                }
                if j % 3 == 1 {
                    self.edge(2, p(u, 0.), p(u + 1. / n as f32, height));
                    self.edge(0, p(u, height), p(u + 1. / n as f32, 0.));
                }
            }
            for v in [0., 0.072, 0.68, 0.92, 1.] {
                self.edge(2, p(0., height * v), p(1., height * v));
            }
            self.edge(0, p(0., height * 0.46), p(1., height * 0.46));
        }
        self.beam(3, [x, y, z], [x, top, z], 0.65);
    }

    // A nib catches on the edge of a column. Anchor the darker strokes
    // on a real corner, rather than adding a shadow across the drawing.
    fn jamb(&mut self, x: f32, z: f32, base: f32, height: f32) {
        for k in 0..6 {
            let v = k as f32 * 0.006;
            self.edge(
                2,
                [x, base - v, z + v],
                [x + v * 0.31, base + height, z + v],
            );
        }
        for k in 0..17 {
            let h = base + height * k as f32 / 17.;
            self.edge(1, [x, h, z], [x, h + height * 0.085, z + 0.074]);
        }
    }

    fn trace(&mut self) {
        // Continuous sight lines through both vanishing points.
        for y in [0., 0.098, 0.24, 0.46, 0.57] {
            for end in [[1.48, y, 0.], [0., y, 1.67]] {
                self.lines[0].push(Beam {
                    a: [0., y, 0.],
                    b: end,
                    over: 1.43,
                    echo: false,
                });
            }
        }
        for i in -3..=8 {
            let j = i as f32 * 0.23;
            self.edge(0, [j, 0., -0.41], [j, 0., 2.9]);
            self.edge(0, [-0.43, 0., j], [2.85, 0., j]);
        }
    }
    fn stair(&mut self) {
        for j in 0..7 {
            let v = -0.185 - j as f32 * 0.031;
            self.edge(2, [v, 0., 0.185], [v, 0., 0.754]);
            self.edge(1, [v, -0.009, 0.186], [v, -0.009, 0.755]);
            self.edge(1, [v, 0., 0.185], [v - 0.031, 0., 0.185]);
        }
        for k in 0..41 {
            let u = k as f32 / 41.;
            self.edge(1, [-0.049, 0., u], [-0.22 + 0.163 * u, 0., u + 0.078]);
        }
    }

    fn build(id: u8) -> Self {
        let mut a = Self::default();
        a.trace();
        match id {
            4 => a.viaduct(),
            5 => a.observatory(),
            _ => a.pavilion(id),
        }
        for (layer, lines) in a.lines.iter_mut().enumerate() {
            // Build up from the foundation. The bridge advances bay by bay
            // instead, and the dome closes radially over its drum.
            let order = |e: &Beam| {
                let [x, y, z] = std::array::from_fn(|i| (e.a[i] + e.b[i]) * 0.5);
                if layer == 0 {
                    y + 0.17 * x - 0.18 * z
                } else if id == 4 {
                    x - z * 0.6 + y * 0.44
                } else if id == 5 {
                    y + 0.081 * (x - 0.5).atan2(z - 0.5)
                } else {
                    y + 0.126 * z + 0.048 * x
                }
            };
            lines.sort_by(|a, b| order(a).total_cmp(&order(b)));
        }
        a
    }
    fn pavilion(&mut self, id: u8) {
        let a = self;
        a.stair();
        a.slab(-0.036, -0.042, 1.08, 1.14, 0.012, 0.013);
        a.facade([0.067, 0.014, 0.095], 0.84, 0.878, 0.205, 7);
        a.jamb(0.067, 0.10, 0.014, 0.20);
        a.jamb(0.067, 0.538, 0.014, 0.20);
        a.slab(-0.054, -0.014, 1.104, 1.18, 0.251, 0.038);
        match id {
            1 => {
                // station hall, long canopy and exposed trusses
                a.facade([0.104, 0.25, 0.11], 0.86, 0.98, 0.217, 9);
                a.slab(0.076, 0.073, 0.97, 1.08, 0.478, 0.021);
                for z in [0.035, 0.411, 0.849, 1.09] {
                    a.beam(3, [-0.102, 0., z], [-0.102, 0.273, z], 0.31);
                    a.edge(2, [-0.104, 0.124, z], [0.072, 0.25, z]);
                }
                a.slab(-0.177, 0.008, 0.33, 1.144, 0.284, 0.025);
            }
            2 => {
                // a coastal lookout
                a.facade([0.028, 0.253, 0.18], 0.35, 0.42, 0.34, 4);
                a.slab(-0.043, 0.12, 0.482, 0.553, 0.609, 0.024);
                a.facade([0.053, 0.611, 0.212], 0.261, 0.26, 0.105, 4);
                a.slab(0.005, 0.164, 0.358, 0.366, 0.731, 0.02);
                a.edge(2, [0.21, 0.72, 0.23], [0.21, 0.83, 0.23]);
            }
            _ => {
                // stepped glass studio
                a.facade([0.032, 0.246, 0.019], 0.59, 0.79, 0.247, 6);
                a.slab(-0.008, -0.031, 0.659, 0.87, 0.514, 0.03);
                a.facade([0.40, 0.238, 0.003], 0.36, 0.273, 0.372, 4);
                a.slab(0.385, -0.03, 0.393, 0.36, 0.621, 0.019);
            }
        }
        for v in [0.16, 0.195, 0.225] {
            a.beam(2, [0.067, v, 0.095], [0.067, v, 0.966], 0.043);
        }
        // Perspective rails along the platform.
        for i in 0..14 {
            let u = 0.08 * i as f32;
            a.edge(2, [u, 0.262, -0.014], [u, 0.326, -0.014]);
        }
        a.edge(3, [0., 0.325, -0.014], [1.04, 0.325, -0.014]);
    }
    fn get(id: u8) -> &'static Self {
        static STUDIES: OnceLock<[Study; 5]> = OnceLock::new();
        &STUDIES.get_or_init(|| std::array::from_fn(|i| Study::build(i as u8 + 1)))[id as usize - 1]
    }
}

// A camera around the diagonal of each footprint. The upright section
// separates as the roof is traced, then seats into the completed columns.
struct Projection {
    center: Pt,
    unit: f32,
    angle: f32,
    yaw: Pt,
    pitch: Pt,
    raise: f32,
    section: f32,
    mirror: f32,
    focal: f32,
    arch: f32,
    shutter: f32,
}
impl Projection {
    fn new(center: Pt, unit: f32, slot: Slot, g: Gesture, angle: f32, pulse: f32) -> Self {
        let u = ramp(g.travel);
        let k = g.written;
        let over = if slot.number % 2 == 0 { u } else { 1. - u };
        let yaw = if slot.subject == 4 {
            0.34 + 0.52 * u
        } else {
            0.58 + 0.54 * over
        };
        let pitch = if slot.subject == 4 {
            0.33 - 0.41 * u
        } else {
            over * 0.51 - 0.09
        };
        let (sy, cy) = yaw.sin_cos();
        let (sp, cp) = pitch.sin_cos();
        Self {
            center,
            unit,
            angle,
            yaw: [sy, cy],
            pitch: [sp, cp],
            raise: match slot.subject {
                5 => 0.83 + 0.17 * ramp(k * 2.4),
                4 => 0.72 + 0.28 * ramp(k * 2.4),
                _ if slot.number > 1 => 0.45 + 0.55 * ramp((k + 0.042) * 2.13),
                _ => 0.04 + 0.96 * ramp((k + 0.042) * 2.13),
            },
            section: (ramp((k - 0.34) * 4.) - ramp((k - 0.70) * 3.36)) * (0.098 + pulse * 0.021),
            // Use the same mechanism for all members sharing a joint.
            arch: if slot.subject == 4 {
                0.65 * (1. - ramp((k - 0.11) / 0.50))
            } else {
                0.
            },
            shutter: if slot.subject == 5 {
                0.42 * (ramp((k - 0.31) / 0.20) - ramp((k - 0.69) / 0.29))
            } else {
                0.
            },
            mirror: slot.side,
            focal: if slot.subject == 4 { 0.51 } else { 0.70 },
        }
    }
    fn project_depth(&self, [x, y, z]: Site) -> (Pt, f32) {
        let [sy, cy] = self.yaw;
        let [sp, cp] = self.pitch;
        // Rotate the two leaves of the dome around the spring line.
        let side = (x - 0.43) * 0.6 - (z - 0.37) * 0.8;
        let angle = (side * 24.).clamp(-1., 1.) * self.shutter;
        let lift = (y - 0.286).max(0.);
        let (s, c) = if angle == 0. {
            (0., 1.)
        } else {
            angle.sin_cos()
        };
        let x = x + 0.6 * lift * s;
        let z = z - 0.8 * lift * s;
        let y = y + lift * (c - 1.) - self.arch * (y - 0.31).max(0.);
        let across = x * cy - z * sy;
        let away = x * sy + z * cy;
        let height = y * self.raise + self.section * ramp((y - 0.17) / 0.16);
        let vertical = 0.202 - height;
        let depth = (1. + self.focal * (away * cp - vertical * sp)).max(0.33);
        let scale = self.unit / depth;
        (
            add(
                self.center,
                rot(
                    [
                        across * scale * self.mirror,
                        (vertical * cp + (0.52 - away) * sp) * scale,
                    ],
                    self.angle,
                ),
            ),
            depth,
        )
    }
    fn project(&self, p: Site) -> Pt {
        self.project_depth(p).0
    }
    fn depth(&self, p: Site) -> f32 {
        self.project_depth(p).1
    }
    fn segment(&self, edge: Beam) -> (Pt, Pt) {
        let a = self.project(edge.a);
        let b = self.project(edge.b);
        if edge.echo {
            (
                add(a, mul([0.0016, -0.0024], self.unit)),
                add(b, mul([-0.001, -0.0016], self.unit)),
            )
        } else if edge.over > 0. {
            (between(a, b, -edge.over), between(a, b, 1. + edge.over))
        } else {
            (a, b)
        }
    }
}

#[derive(Clone, Copy)]
struct Reserve {
    lo: Pt,
    hi: Pt,
}
impl Reserve {
    fn interval(&self, a: Pt, b: Pt) -> Option<Pt> {
        let mut enter = 0f32;
        let mut leave = 1f32;
        for i in 0..2 {
            let dx = b[i] - a[i];
            if dx.abs() < 0.0001 {
                if a[i] < self.lo[i] || a[i] > self.hi[i] {
                    return None;
                }
            } else {
                let s = (self.lo[i] - a[i]) / dx;
                let t = (self.hi[i] - a[i]) / dx;
                enter = enter.max(s.min(t));
                leave = leave.min(s.max(t));
            }
            if enter >= leave {
                return None;
            }
        }
        Some([enter, leave])
    }
}

impl Canvas<'_> {
    fn draft_site(
        &mut self,
        frame: &Frame,
        view: &View,
        slot: Slot,
        g: Gesture,
        pan: Pt,
        alpha: f32,
        reserves: &[Clearance],
    ) -> Guide {
        let [w, h, top, body] = view.area;
        let tall = slot.subject == 2 || slot.subject == 5;
        let wide = slot.subject == 4;
        let across = slot.script == Script::Sweep || slot.stock == Stock::Detail;
        let [x, y, unit] = if slot.rest {
            [0.50, 0.581, (w * 0.79).min(body * 1.35)]
        } else if slot.subject == 5 {
            [0.50 + slot.side * 0.24, 0.60, (w * 0.469).min(body * 1.09)]
        } else if slot.subject == 2 && slot.script == Script::Columns {
            [
                0.50 + slot.side * 0.185,
                0.575,
                (w * 0.638).min(body * 1.23),
            ]
        } else if slot.stock == Stock::Detail {
            [0.50 + slot.side * 0.149, 0.735, (w * 0.72).min(body * 1.20)]
        } else if across {
            [0.50, 0.694, (w * 0.85).min(body * 1.303)]
        } else {
            [
                0.5 + slot.side * (if wide { 0.217 } else { 0.225 }),
                0.618,
                (w * 0.572).min(body * 1.26),
            ]
        };
        let aim = mul(frame.pass.kind.step(), frame.pass.mix);
        let project = |x: f32, y: f32| {
            add(
                pan,
                frame.eye.project([w * x, top + body * y], aim, view.area),
            )
        };
        let center = project(x, y);
        let still = self.display.visual.reduced(self.display.reduced);
        let pulse = if still { 0. } else { view.take.rhythm.accent };
        if let Stock::Dial(count) = slot.stock {
            let pivot = project(0.50 + slot.side * 0.211, 0.51);
            let size = (w * 0.176).min(body * 0.322) * frame.eye.zoom;
            return self.chronometer(frame, pivot, size, g, alpha, pulse, count);
        }
        let unit = unit
            * frame.eye.zoom
            * (if slot.subject == 2 {
                0.79
            } else if slot.subject == 1 {
                0.92
            } else if slot.subject == 5 {
                1.072
            } else if wide && across {
                1.16
            } else {
                1.
            });

        let mut camera = Projection::new(center, unit, slot, g, frame.eye.angle, pulse);
        if slot.subject == 5 && !slot.rest {
            // Rebase the observatory around the hinge, not around a corner
            // of its bounding box. Its equator continues the station dial.
            let pivot = project(0.50 + slot.side * 0.211, 0.51);
            let hinge = camera.project(structures::drum(0., 0., 0.286));
            camera.center = add(center, add(pivot, mul(hinge, -1.)));
        }
        let d = frame.draft;
        let study = Study::get(slot.subject);
        let mut moving = Study::default();
        match slot.subject {
            1 => moving.station(g, pulse),
            2 => moving.coast(g, pulse),
            3 => moving.city(g, pulse),
            4 => moving.railway(g, pulse),
            _ => moving.armillary(g, pulse),
        }
        let visibility = visibility::Visibility::new(&camera, slot, g, pulse);
        let pens = [
            (d.paints.ink, 0.29, 0.00076),
            (d.guide, 0.64, 0.00096),
            (d.paints.ink, 0.74, 0.00121),
            (d.paints.ink, 0.94, 0.00228),
            (d.focus, 0.91, 0.00295),
        ];
        let screen = Reserve {
            lo: [-3., -3.],
            hi: [w + 3., h + 3.],
        };
        // The mark at the end of a lyric's leader follows an actual member,
        // not a hand-off between individual strokes of the drawing.
        let joint = camera.project(match slot.subject {
            4 => {
                let s = 1.45 * (g.written - 0.5);
                [
                    0.58 + 0.89 * s - 0.052,
                    0.263 + 0.369 * (1. - (s / 0.725).powi(2)),
                    0.454 - 0.456 * s - 0.102,
                ]
            }
            5 => {
                let theta = 1.57 * ramp(g.written);
                [
                    0.43 - 0.283 * theta.cos(),
                    0.286 + 0.354 * theta.sin(),
                    0.37 - 0.212 * theta.cos(),
                ]
            }
            2 => [0.028, 0.253 + 0.34 * g.written, 0.18],
            _ => [0.067, 0.014 + 0.205 * g.written, 0.095],
        });
        for (layer, (color, density, weight)) in pens.into_iter().enumerate() {
            let lines = &study.lines[layer];
            let width = (unit * weight).clamp(0.62, 3.25);
            let mut paths =
                [1., 0.94, 0.84, 0.70].map(|k| PathBuilder::stroke(px((width * k).max(0.49))));
            let mut ghost = PathBuilder::stroke(px((width * 0.62).max(0.52)));
            let mut tip = PathBuilder::stroke(px((width * 1.14).max(1.1)));
            // The construction web anticipates the phrase. Its dark cut,
            // hatching and coloured strike follow in separate passes.
            let k = g.written.clamp(0., 1.);
            let reach = match layer {
                0 => 0.81 + 0.42 * k,
                1 => 0.019 + 1.21 * k,
                2 => 0.10 + 1.11 * k.powf(0.78),
                3 => 0.205 + 1.026 * k.powf(0.67),
                _ => 1.26 * k,
            };
            let base = match slot.subject {
                5 => 0.46,
                4 => 0.34,
                _ if slot.number > 1 => 0.24,
                _ => 0.,
            };
            let reach = reach + (1.16 - reach).max(0.) * base;
            let draw = |path: &mut PathBuilder, a: Pt, b: Pt| {
                path.move_to(self.p(a[0], a[1]));
                path.line_to(self.p(b[0], b[1]));
            };
            for (j, e) in lines.iter().chain(&moving.lines[layer]).enumerate() {
                let (a, b) = camera.segment(*e);
                let dynamic = j >= lines.len();
                let t = if dynamic {
                    let index = (j - lines.len()) as f32 / moving.lines[layer].len().max(1) as f32;
                    let delay = if slot.subject == 1 {
                        0.28
                    } else if slot.subject == 4 {
                        -0.145
                    } else {
                        0.
                    };
                    ramp((k + 0.12 - delay - index * 0.17) * 4.26)
                } else {
                    ramp((reach - j as f32 / lines.len().max(1) as f32) * 4.58)
                };
                let Some([left, right]) = screen.interval(a, b) else {
                    continue;
                };
                let prelim = !dynamic && (layer == 3 || layer == 2);
                if t < 0.0001 && !prelim {
                    continue;
                }
                let reverse = j % 3 == 0;
                let (start, end) = if reverse { (1. - t, 1.) } else { (0., t) };
                let wobble = ((j * 331 % 173) as f32 / 173. - 0.5) * unit * 0.00185;
                let point_at = |u: f32| {
                    add(
                        between(a, b, u),
                        mul([wobble, -wobble * 0.61], 4. * u * (1. - u)),
                    )
                };
                visibility.visible(*e, layer, dynamic, |lo, hi| {
                    let (lo, hi) = (lo.max(left), hi.min(right));
                    if lo >= hi {
                        return;
                    }
                    if prelim && t < 0.999 {
                        let (m, n) = if reverse {
                            (lo, hi.min(start))
                        } else {
                            (lo.max(end), hi)
                        };
                        if m < n {
                            feather(
                                between(a, b, m),
                                between(a, b, n),
                                reserves,
                                |level, p, q| {
                                    if level <= 1 {
                                        draw(&mut ghost, p, q)
                                    }
                                },
                            );
                        }
                    }
                    let (lo, hi) = (lo.max(start), hi.min(end));
                    if lo >= hi {
                        return;
                    }
                    let mut stroke = |m, n| {
                        feather(point_at(m), point_at(n), reserves, |level, p, q| {
                            draw(&mut paths[level], p, q)
                        })
                    };
                    if !e.echo && layer >= 2 && lo < 0.51 && hi > 0.51 {
                        stroke(lo, 0.51);
                        stroke(0.51, hi);
                    } else {
                        stroke(lo, hi);
                    }
                    if layer == 3 && (0.04..0.96).contains(&t) {
                        let (m, n) = if reverse {
                            (lo, hi.min(start + 0.22 * t))
                        } else {
                            (lo.max(end - 0.22 * t), hi)
                        };
                        if m < n {
                            feather(point_at(m), point_at(n), reserves, |level, p, q| {
                                if level == 0 {
                                    draw(&mut tip, p, q)
                                }
                            });
                        }
                    }
                });
            }
            let thin = if tall && layer == 0 { 0.84 } else { 1. };
            let ink = Hsla::from(rgb(color));
            if layer == 3 || layer == 2 {
                self.path(ghost, ink, alpha * 0.252);
            }
            for (path, shade) in paths.into_iter().zip([1., 0.62, 0.28, 0.066]) {
                self.path(path, ink, alpha * density * thin * shade);
            }
            if layer == 3 {
                self.path(tip, rgb(d.focus).into(), alpha * (0.84 + 0.16 * pulse));
            }
        }
        Guide::projected(&camera, slot, joint)
    }

    pub(super) fn drawing(
        &mut self,
        frame: &Frame,
        view: &View,
        reserves: &[Clearance],
    ) -> [Pt; 2] {
        let w = view.area[0];
        if frame.old.stock == Stock::Instrument {
            let strength = self.display.visual.amplitude(self.display.reduced);
            let site = |i: usize| Slot {
                number: i + 1,
                subject: [4, 5, 3, 2, 1][i % 5],
                ..frame.old
            };
            let clock = if strength > 0. {
                view.take.clock / 7.8
            } else {
                0.76
            };
            let index = clock.floor() as usize;
            let beat = clock.fract();
            let mix = ramp((beat - 0.80) * 5.);
            let mut first = None;
            for (id, k, dx, opacity) in [
                (index, beat, -mix, 1. - mix),
                (index + 1, beat - 1., 1. - mix, mix),
            ] {
                if opacity <= 0.001 {
                    continue;
                }
                let g = Gesture {
                    travel: ((k + 0.10) / 1.08).clamp(0., 1.),
                    written: if strength <= 0. {
                        1.
                    } else {
                        ((k + 0.08) * 1.18).clamp(0., 1.)
                    },
                };
                let shape =
                    self.draft_site(frame, view, site(id), g, [dx * w * 0.29, 0.], opacity, &[]);
                if let Some(start) = first {
                    self.match_cut(frame, start, shape, mix, &[]);
                }
                first = Some(shape);
            }
            return [[0.; 2]; 2];
        }
        let crossing =
            frame.old.number != frame.new.number && !frame.old.continuous_rail(frame.new);
        let a = self.draft_site(
            frame,
            view,
            frame.old,
            frame.gestures[0],
            [0.; 2],
            if crossing {
                1. - ramp((frame.pass.mix - 0.23) / 0.64)
            } else {
                1.
            },
            reserves,
        );
        let b = if crossing {
            self.draft_site(
                frame,
                view,
                frame.new,
                frame.gestures[1],
                [0.; 2],
                ramp((frame.pass.mix - 0.135) / 0.625),
                reserves,
            )
        } else {
            a
        };
        if crossing {
            self.match_cut(frame, a, b, frame.pass.mix, reserves);
        }
        [a.joint, b.joint]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_same_roof_changes_projection_and_rises_off_the_foundation() {
        let slot = Slot {
            stock: Stock::Study,
            number: 1,
            subject: 1,
            at: 0.,
            side: 1.,
            script: Script::Lines,
            pair: false,
            second: false,
            rest: false,
        };
        let lens = |t| {
            Projection::new(
                [0., 0.],
                1000.,
                slot,
                Gesture {
                    written: t,
                    travel: t,
                },
                0.,
                0.,
            )
        };
        let height = |c: Projection| c.project([0., 0., 0.])[1] - c.project([0., 0.5, 0.])[1];
        assert!(height(lens(0.)) < 100.);
        assert!(height(lens(0.60)) > height(lens(1.)) + 30.);
        for id in 1..=5 {
            let study = Study::get(id);
            for t in [0., 0.3, 0.6, 0.9, 1.] {
                let c = lens(t);
                assert!(study.lines.iter().all(|l| !l.is_empty()
                    && l.iter().all(|e| {
                        let (a, b) = c.segment(*e);
                        a.iter().chain(&b).all(|n| n.is_finite())
                    })));
            }
        }
    }
}

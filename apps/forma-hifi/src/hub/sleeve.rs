//! A small collection of printed sleeves for tracks with no artwork.
//! Deterministic album identity, kept out of the colour and audio analysers.
use super::*;
use gpui::{Bounds, PathBuilder, point, size};

const INKS: [[u32; 4]; 6] = [
    [0x153844, 0x436d67, 0xffc477, 0xdceacc],
    [0x742e39, 0xbc5945, 0xffdb9e, 0xffeee1],
    [0x1c274c, 0x46578e, 0xffac83, 0xc2dfef],
    [0x373149, 0x705769, 0xf4cd9c, 0xffdecd],
    [0x194648, 0x417c89, 0xffbe84, 0xa3e4e1],
    [0x1a2937, 0x294856, 0xe99573, 0xfbdfae],
];

fn edition(key: &str) -> u32 {
    key.as_bytes()
        .iter()
        .fold(0x811c9dc5, |a, &b| (a ^ b as u32).wrapping_mul(16777619))
}

impl AppState {
    pub(crate) fn record_sleeve(track: &forma_library::Track, side: f32) -> gpui::Div {
        let key = if track.album.trim().is_empty() {
            &track.title
        } else {
            &track.album
        };
        let seed = edition(key);
        let [dark, light, sun, ink] = INKS[seed as usize % INKS.len()];
        let gradient = linear_gradient(
            155.,
            linear_color_stop(rgb(light), 0.),
            linear_color_stop(rgb(dark), 1.),
        );
        artwork_placeholder(side, gradient).child(
            canvas(
                |_, _, _| (),
                move |b, _, w, _| {
                    let pos = |x: f32, y: f32| {
                        point(b.origin.x + px(x * side), b.origin.y + px(y * side))
                    };
                    let r = side * 0.13;
                    let u = 0.30 + ((seed >> 8) % 41) as f32 * 0.01;
                    let c = pos(u, 0.33);
                    w.paint_quad(
                        gpui::fill(
                            Bounds::new(
                                point(c.x - px(r), c.y - px(r)),
                                size(px(2. * r), px(2. * r)),
                            ),
                            rgb(sun),
                        )
                        .corner_radii(px(r)),
                    );
                    let small = side < 86.;
                    if !small {
                        w.paint_quad(
                            gpui::outline(
                                Bounds::new(
                                    point(c.x - px(1.24 * r), c.y - px(1.24 * r)),
                                    size(px(2.48 * r), px(2.48 * r)),
                                ),
                                color_alpha(sun, 95),
                                Default::default(),
                            )
                            .corner_radii(px(1.24 * r)),
                        );
                    }
                    let steps = if small { 18 } else { 44 };
                    let layers = if small { 6 } else { 19 };
                    let phase = (seed % 97) as f32 * 0.06;
                    let mut path = PathBuilder::stroke(px((side
                        * if small { 0.017 } else { 0.0045 })
                    .max(0.68)));
                    for row in 0..layers {
                        let t = row as f32 / (layers - 1) as f32;
                        for j in 0..=steps {
                            let x = j as f32 / steps as f32;
                            let envelope = 4. * x * (1. - x);
                            let y = 0.51
                                + t * 0.30
                                + envelope
                                    * (1. - 0.68 * t)
                                    * (0.07 * (6.8 * x + phase + 1.9 * t).sin()
                                        + 0.025 * (16. * x - phase - 2.2 * t).cos());
                            let pt = pos(0.075 + 0.85 * x, y);
                            if j == 0 {
                                path.move_to(pt);
                            } else {
                                path.line_to(pt);
                            }
                        }
                    }
                    if let Ok(lines) = path.build() {
                        w.paint_path(lines, color_alpha(ink, 209));
                    }
                },
            )
            .absolute()
            .inset_0(),
        )
    }

    pub(super) fn shelf_sleeve(
        &self,
        cover: Option<std::sync::Arc<gpui::RenderImage>>,
        track: Option<usize>,
        side: f32,
    ) -> AnyElement {
        if cover.is_none()
            && let Some(song) = track.and_then(|i| self.tracks.get(i))
        {
            return Self::record_sleeve(song, side).into_any_element();
        }
        Self::collection_artwork(cover, side, self.palette())
    }
}
#[test]
fn sleeves_have_a_stable_album_key() {
    assert_eq!(edition("第一班车"), 0x2e9d2406);
    assert_ne!(edition("第一班车"), edition("夜風"));
}

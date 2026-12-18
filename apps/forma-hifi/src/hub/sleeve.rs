//! A coverless release occupies the same slot as real artwork. Its pane
//! contains only translucent material and two cubic seams. Nothing is
//! generated in the artwork store, and no metadata is printed on the pane.
use super::*;
use gpui::{Bounds, PathBuilder, point};
use std::sync::Arc;

const INKS: [[u32; 4]; 6] = [
    [0x345361, 0x82a7b7, 0xc6e4ed, 0xe6f3f6],
    [0x684c4e, 0xbe9798, 0xe0cfc5, 0xf9eae4],
    [0x374667, 0x90a1c4, 0xd0d9ed, 0xe3ebf3],
    [0x52465b, 0xa79cb3, 0xdfd6e6, 0xf5eff7],
    [0x284e47, 0x88ad9f, 0xc6dfd8, 0xe3f2ed],
    [0x574a36, 0xbba784, 0xe2d6c1, 0xf5efe1],
];
pub(super) fn sleeve_inks(key: &str) -> [u32; 4] {
    INKS[edition(key) as usize % INKS.len()]
}
fn edition(key: &str) -> u32 {
    key.as_bytes()
        .iter()
        .fold(0x811c9dc5, |a, &b| (a ^ b as u32).wrapping_mul(16777619))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Sleeve {
    seed: u32,
    dark: bool,
}
impl Sleeve {
    pub(crate) fn new(album: &str, track: &str, dark: bool) -> Self {
        let key = match album.trim() {
            "" => track.trim(),
            s => s,
        };
        Self {
            seed: edition(key),
            dark,
        }
    }
}
impl AppState {
    pub(super) fn song_sleeve(
        &self,
        song: &netease::OnlineSong,
        size: f32,
        request: bool,
    ) -> AnyElement {
        if let Some(img) = self.song_thumbnail(song, request) {
            return Self::collection_artwork(Some(img), size, self.palette());
        }
        Self::glass_cover(
            Sleeve::new(&song.album, &song.title, self.palette().is_dark()),
            size,
        )
        .into_any_element()
    }
    pub(crate) fn current_sleeve(&self) -> Option<Sleeve> {
        let dark = self.palette().is_dark();
        if let Some(song) = &self.pending_online {
            return Some(Sleeve::new(&song.album, &song.title, dark));
        }
        if let Some(song) = &self.now_online {
            let album = self
                .online_queue
                .get(self.online_queue_pos)
                .filter(|s| {
                    song.id.as_ref() == Some(&s.id) && song.provider.as_ref() == Some(&s.provider)
                })
                .map_or("", |s| s.album.as_str());
            return Some(Sleeve::new(album, &song.title, dark));
        }
        let song = self.current_track()?;
        Some(Sleeve::new(&song.album, &song.title, dark))
    }
    pub(crate) fn glass_cover(glass: Sleeve, side: f32) -> gpui::Div {
        div().relative().size(px(side)).flex_none().child(
            canvas(|_, _, _| (), move |b, _, w, _| paint_sleeve(w, b, glass))
                .absolute()
                .inset_0(),
        )
    }
    pub(super) fn shelf_sleeve(
        &self,
        cover: Option<Arc<gpui::RenderImage>>,
        track: Option<usize>,
        side: f32,
    ) -> AnyElement {
        if cover.is_none()
            && let Some(song) = track.and_then(|i| self.tracks.get(i))
        {
            return Self::glass_cover(
                Sleeve::new(&song.album, &song.title, self.palette().is_dark()),
                side,
            )
            .into_any_element();
        }
        Self::collection_artwork(cover, side, self.palette())
    }
}

type Curve = [[f32; 2]; 4];
// Endpoints meet straight sections of the rim. Horizontal and vertical
// reflection preserve this guarantee through every size of the handoff.
fn facets(seed: u32) -> [Curve; 2] {
    let t = |n: u32| ((seed >> n) & 255) as f32 / 255.;
    let a = t(3);
    let b = t(12);
    let c = t(20);
    let mut curves = [
        [
            [0., 0.49 + a * 0.20],
            [0.22 + 0.21 * b, 0.47 + 0.39 * c],
            [0.39 + 0.17 * a, 0.33 + 0.11 * b],
            [0.62 - 0.21 * c, 0.],
        ],
        [
            [0.41 + a * 0.17, 1.],
            [0.39 + 0.28 * c, 0.61 - 0.22 * a],
            [0.71 + 0.1 * b, 0.26 + 0.25 * c],
            [1., 0.36 + b * 0.23],
        ],
    ];
    if seed & 4 != 0 {
        curves[0][1] = [0.39, 0.59 + a * 0.13];
        curves[0][2] = [0.76, 0.30 + 0.15 * b];
        curves[1][1] = [0.23 + 0.06 * c, 0.64];
        curves[1][2] = [0.48 + b * 0.15, 0.17 + a * 0.16];
    }
    for [x, y] in curves.iter_mut().flatten() {
        if seed & 1 != 0 {
            *x = 1. - *x
        }
        if seed & 2 != 0 {
            *y = 1. - *y
        }
        if seed & 0x8000_0000 != 0 {
            std::mem::swap(x, y)
        }
    }
    curves
}
pub(super) fn paint_sleeve(w: &mut Window, b: Bounds<gpui::Pixels>, sleeve: Sleeve) {
    if !w.content_mask().bounds.intersects(&b) {
        return;
    }
    let side = f32::from(b.size.width).min(b.size.height.into());
    if side < 1. {
        return;
    }
    let Sleeve { seed, dark } = sleeve;
    let [ink, mid, light, ice] = INKS[seed as usize % INKS.len()];
    let radius = cover_corner_radius(side);
    let hair = (1. / w.scale_factor().max(1.)).max(0.6);
    let glaze = |w: &mut Window, angle, c1, c2, length| {
        forma_ui::paint_squircle_fill(
            w,
            b,
            radius,
            CONTINUOUS_RECT_SMOOTHNESS,
            linear_gradient(
                angle,
                linear_color_stop(c1, 0.),
                linear_color_stop(c2, length),
            ),
        )
    };
    // A clear core with restrained edge tint. All layers transmit the
    // surrounding material, including when the desktop shows through.
    let angle = 112. + ((seed >> 8) % 50) as f32;
    if dark {
        glaze(w, angle, color_alpha(mid, 85), rgba(0x10182274), 1.);
        glaze(
            w,
            angle + 170.,
            color_alpha(ink, 148),
            color_alpha(ink, 0),
            0.74,
        );
    } else {
        glaze(w, angle, color_alpha(ice, 128), color_alpha(mid, 82), 1.);
        glaze(
            w,
            angle + 170.,
            color_alpha(mid, 58),
            color_alpha(light, 0),
            0.62,
        );
    }
    glaze(
        w,
        148.,
        rgba(if dark { 0xffffff1c } else { 0xffffff5a }),
        rgba(0xffffff00),
        0.46,
    );
    if side >= 12. {
        let pad = (hair * 0.65 / side).min(0.08);
        let local = |[x, y]: [f32; 2]| {
            point(
                b.origin.x + px(side * lerp(pad, 1. - pad, x)),
                b.origin.y + px(side * lerp(pad, 1. - pad, y)),
            )
        };
        for (i, curve) in facets(seed).into_iter().enumerate() {
            let [p, a, c, q] = curve.map(local);
            let weight = (side * 0.0027).clamp(hair, 1.6);
            // Narrow tapered glass refraction adjoining the bright edge.
            if side > 46. {
                let bend = px(side * (if i == 0 { 0.110 } else { -0.076 }));
                let mut facet = PathBuilder::fill();
                facet.move_to(p);
                facet.cubic_bezier_to(q, a, c);
                facet.cubic_bezier_to(
                    p,
                    point(c.x + bend, c.y + bend * 0.48),
                    point(a.x + bend * 0.55, a.y + bend),
                );
                facet.close();
                if let Ok(path) = facet.build() {
                    let tint = if i == 0 {
                        0xffffff
                    } else if dark {
                        light
                    } else {
                        ink
                    };
                    w.paint_path(
                        path,
                        linear_gradient(
                            152. + 110. * i as f32,
                            linear_color_stop(color_alpha(tint, if i == 0 { 47 } else { 23 }), 0.),
                            linear_color_stop(color_alpha(tint, 0), 1.),
                        ),
                    );
                }
            }
            let mut edge = PathBuilder::stroke(px(weight));
            edge.move_to(p);
            edge.cubic_bezier_to(q, a, c);
            if let Ok(path) = edge.build() {
                let (tint, alpha) = match (dark, i) {
                    (true, 0) => (0xffffff, 141),
                    (true, _) => (ice, 78),
                    (false, 0) => (0xffffff, 235),
                    (false, _) => (ink, 83),
                };
                w.paint_path(path, color_alpha(tint, alpha));
            }
        }
    }
    forma_ui::paint_squircle_border(
        w,
        b,
        radius,
        CONTINUOUS_RECT_SMOOTHNESS,
        hair,
        rgba(if dark { 0xffffff41 } else { 0xffffffad }),
    );
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sleeves_have_a_stable_album_key() {
        let a = Sleeve::new("风铃", "Overture", false);
        assert_eq!(a, Sleeve::new("  风铃 ", "Interlude", false));
        assert_eq!(a, Sleeve::new("", "风铃", false));
        assert_ne!(a, Sleeve::new("", "Spring", false));
        assert_eq!(facets(a.seed), facets(Sleeve::new("风铃", "", true).seed));
    }
    #[test]
    fn glass_lines_meet_the_straight_rim_at_every_orientation() {
        for i in 0..2048 {
            for curve in facets(edition(&i.to_string())) {
                for pt in curve {
                    assert!(pt.iter().all(|v| (0.0..=1.0).contains(v)))
                }
                for [x, y] in [curve[0], curve[3]] {
                    let rim = |v| v == 0. || v == 1.;
                    let mid = |v| (0.30..=0.70).contains(&v);
                    assert!(rim(x) && mid(y) || rim(y) && mid(x));
                }
            }
        }
    }
}

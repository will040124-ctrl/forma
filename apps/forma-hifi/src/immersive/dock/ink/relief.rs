//! Light from above left. The cast contracts as the glyph sinks, then the
//! bright lip moves to the bottom edge of the impression.
use super::{Mark, Shape};
use forma_ui::{ControlPalette, ReliefPose};
use gpui::{
    Background, CachedPath, Path, Pixels, Point, Window, linear_color_stop, linear_gradient, point,
    px, rgb,
};

struct Layer {
    offset: Point<Pixels>,
    paint: Background,
}

fn enamel(p: ControlPalette, dark: bool) -> u32 {
    // Keep a custom accent. On monochrome decks the seated lettering needs
    // its own tint, including when reduced motion removes the depth cue.
    if p.accent != p.text {
        p.accent
    } else if dark {
        0xf8d5a2
    } else {
        0x56351f
    }
}

fn layers(p: ControlPalette, state: Option<ReliefPose>, disc: bool) -> [Layer; 4] {
    let Some(state) = state else {
        // Disabled keys have no cast, bevel, hover or travel.
        return std::array::from_fn(|i| Layer {
            offset: Point::default(),
            paint: rgb(p.text).opacity(if i == 3 { 1. } else { 0. }).into(),
        });
    };
    let dark = p.is_dark();
    let (depth, press, hover) = (state.depth, state.press, state.hover);
    let lift = (1. - depth) * hover;
    let travel = if state.reduced {
        0.
    } else if disc {
        1.25 * press - 0.18 * lift
    } else {
        1.12 * depth + 0.44 * press - 0.64 * lift
    };
    let light = rgb(0xfffdf7);
    let shade = rgb(if dark { 0x050508 } else { 0x241c18 });
    let ink = rgb(p.text).blend(rgb(enamel(p, dark)).opacity(state.selection));
    // Without travel, a held key and its latched state can share the same
    // bevel. Attenuate only the ink while held, keeping all contours fixed.
    let ink = if state.reduced {
        ink.blend(rgb(p.canvas).opacity(0.24 * press))
    } else {
        ink
    };
    // The exposed surface reflects more of the source than a recessed
    // inscription. Keep the colour of the enamel in the lower reflection.
    let reflection = 1. - 0.72 * state.selection;
    let top = if dark {
        ink.blend(light.opacity((0.64 + 0.25 * hover) * reflection))
    } else {
        ink.blend(light.opacity((0.22 + 0.07 * hover) * reflection))
    };
    let bottom = if dark {
        ink.blend(shade.opacity(0.23 - 0.07 * hover))
    } else {
        ink.blend(rgb(0x070809).opacity(0.44))
    };
    let upper = top.blend(bottom.opacity(depth));
    let lower = bottom.blend(top.opacity(depth * (0.91 - 0.27 * press)));
    let face = linear_gradient(
        151.,
        linear_color_stop(upper, 0.),
        linear_color_stop(lower, 1.),
    );
    let edge = if dark {
        ink.blend(shade.opacity(0.65))
    } else {
        shade
    };
    // At the plane of the deck neither edge is exposed. Fade through zero
    // instead of mixing two opaque, opposing bevels into a grey outline.
    let slope = 1. - 2. * depth;
    let lit = light.opacity(if dark { 0.40 } else { 0.94 });
    let (crown, underside) = if slope >= 0. {
        (lit.opacity(slope), edge.opacity(0.60 * slope))
    } else {
        (shade.opacity(-0.86 * slope), lit.opacity(-slope))
    };
    let raised = slope.max(0.);
    let height = if state.reduced {
        1.
    } else {
        0.53 + 0.47 * raised + 0.19 * lift
    };
    let cast = shade.opacity((if dark { 0.33 } else { 0.16 }) * raised * (1. + 0.16 * hover));
    // The play legend rests on its porcelain face, much closer to the
    // receiving surface than the freestanding transport and utility marks.
    let relief = if disc { 0.70 } else { 1. };
    let layer = |x, y, paint| Layer {
        offset: point(px(x * relief), px(y * relief + travel)),
        paint,
    };
    [
        layer(0.55 * height, 1.18 * height, cast.into()),
        layer(0.28, 0.61, underside.into()),
        layer(-0.26, -0.55, crown.into()),
        layer(0., 0., face),
    ]
}

struct Contour {
    path: Path,
    alpha: f32,
    cached: CachedPath,
}

#[derive(Default)]
struct Pass {
    geometry: Option<(Shape, Point<Pixels>)>,
    contours: [Option<Contour>; 2],
}

impl Pass {
    fn paint(&mut self, w: &mut Window, shape: Shape, origin: Point<Pixels>, paint: Background) {
        if paint.is_transparent() {
            return;
        }
        if self.geometry != Some((shape, origin)) {
            self.geometry = Some((shape, origin));
            self.contours = shape.paths(origin).map(|(path, alpha)| {
                path.map(|path| Contour {
                    path,
                    alpha,
                    cached: CachedPath::default(),
                })
            });
        }
        for part in self.contours.iter_mut().flatten() {
            w.paint_cached_path(&mut part.cached, paint.opacity(part.alpha), || {
                Some(part.path.clone())
            });
        }
    }
}

pub(super) fn paint(
    w: &mut Window,
    origin: Point<Pixels>,
    shape: Shape,
    palette: ControlPalette,
    state: Option<ReliefPose>,
) {
    let disc = matches!(shape.mark, Mark::Play | Mark::Retry);
    // One bounded cache per mounted key. GPUI re-bins on DPI or clip changes
    // and always applies the current colour and the dock's folding opacity.
    w.with_global_id("dock-ink".into(), |id, w| {
        w.with_element_state(id, |prior: Option<Box<[Pass; 4]>>, w| {
            let mut passes = prior.unwrap_or_default();
            for (pass, layer) in passes.iter_mut().zip(layers(palette, state, disc)) {
                pass.paint(w, shape, origin + layer.offset, layer.paint);
            }
            ((), passes)
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::immersive::dock::ink::Pose;
    use gpui::{Bounds, ContentMask, PaintedPath, size};

    #[test]
    fn seated_enamel_survives_monochrome_palettes_without_a_cast() {
        for p in [ControlPalette::LIGHT, ControlPalette::DARK] {
            let tint = enamel(p, p.is_dark());
            assert_ne!(tint, p.text);
            assert!(forma_ui::contrast_ratio(tint, p.canvas) > 7.);
            let latched = ReliefPose {
                reduced: true,
                selection: 1.,
                depth: 0.9,
                ..Default::default()
            };
            let at = |s| layers(p, Some(s), false);
            let seated = at(latched);
            let plain = at(ReliefPose {
                selection: 0.,
                ..latched
            });
            assert_ne!(seated[3].paint, plain[3].paint);
            assert_eq!(seated[3].offset, Point::default());
            assert!(seated[0].paint.is_transparent());
            let flush = at(ReliefPose {
                depth: 0.5,
                ..latched
            });
            assert!(flush[..3].iter().all(|l| l.paint.is_transparent()));
        }
        let warm = crate::state::base_palette(true);
        assert_eq!(enamel(warm, false), warm.accent);
    }

    #[test]
    fn stationary_hold_and_release_keep_distinct_ink_with_zero_displacement() {
        for p in [crate::state::base_palette(true), crate::state::base_palette(false)] {
            for selection in [0., 1.] {
                let held = ReliefPose {
                    reduced: true, hover: 1., press: 1., depth: 1., selection,
                };
                let up = ReliefPose { press: 0., ..held };
                let a = layers(p, Some(held), false);
                let b = layers(p, Some(up), false);
                assert_ne!(a[3].paint, b[3].paint);
                assert_eq!(a[3].offset, Point::default());
                assert_eq!(a[3].offset, b[3].offset);
                assert!(a[0].paint.is_transparent());
            }
        }
    }

    #[test]
    fn light_and_dark_keys_flatten_the_cast_and_reverse_the_bevel() {
        for palette in [ControlPalette::LIGHT, ControlPalette::DARK] {
            for disc in [false, true] {
                let idle = ReliefPose::default();
                let hover = ReliefPose { hover: 1., ..idle };
                let down = ReliefPose {
                    depth: 1.,
                    press: 1.,
                    ..hover
                };
                let at = |s| layers(palette, Some(s), disc);
                let [cast, lower, upper, face] = at(idle);
                assert!(cast.offset.x > px(0.) && cast.offset.y > lower.offset.y);
                assert!(upper.offset.x < px(0.) && upper.offset.y < px(0.));
                assert!(at(hover)[3].offset.y < face.offset.y);
                assert!(face.offset.y < at(down)[3].offset.y);
                assert!(at(down)[0].paint.is_transparent());
                let red = |layer: &Layer| layer.paint.as_solid().unwrap().to_rgb().r;
                assert!(red(&upper) > red(&lower));
                assert!(red(&at(down)[2]) < red(&at(down)[1]));
                if !disc {
                    let selected = ReliefPose {
                        depth: 0.9,
                        selection: 1.,
                        ..idle
                    };
                    let seat = at(selected)[3].offset.y;
                    assert!(face.offset.y < seat && seat < at(down)[3].offset.y);
                }

                let still = at(ReliefPose {
                    reduced: true,
                    ..down
                });
                assert_eq!(
                    at(idle).map(|l| l.offset),
                    still.each_ref().map(|l| l.offset)
                );
                assert_ne!(still[3].paint, face.paint);
                let disabled = layers(palette, None, disc);
                assert!(disabled[..3].iter().all(|l| l.paint.is_transparent()));
                assert_eq!(disabled[3].offset, Point::default());
            }
        }
    }

    #[test]
    fn dock_motion_does_not_rebuild_unrelated_keys() {
        let still = Pose::default();
        let playing = Pose {
            busy: 1.,
            phase: 5.75,
            ..still
        };
        for mark in [
            Mark::Previous,
            Mark::Next,
            Mark::Lyrics,
            Mark::Queue,
            Mark::Mute,
        ] {
            assert!(Shape::new(mark, still, false) == Shape::new(mark, playing, false));
        }
        let frozen = Pose { busy: 1., ..still };
        assert!(Shape::new(Mark::Play, playing, true) == Shape::new(Mark::Play, frozen, true));
        assert!(Shape::new(Mark::Play, playing, false) != Shape::new(Mark::Play, frozen, false));
    }

    #[test]
    fn every_silhouette_stays_in_the_smallest_key_at_fractional_dpi() {
        use Mark::*;
        let mask = ContentMask {
            bounds: Bounds::new(point(px(0.), px(0.)), size(px(30.), px(40.))),
        };
        for mark in [
            Previous,
            Play,
            Next,
            Mute,
            Lyrics,
            Queue,
            Like,
            Download,
            Shuffle,
            Repeat,
            Stage,
            #[cfg(windows)]
            Mini,
            Center,
            Retry,
        ] {
            let origin = mask.bounds.center() - point(px(mark.side() / 2.), px(mark.side() / 2.));
            for t in [0., 0.25, 0.5, 0.75, 1.] {
                let pose = Pose {
                    mix: t,
                    busy: t,
                    volume: 1. - t,
                    phase: 3.2 * t,
                    pulse: (std::f32::consts::PI * t).sin(),
                    one: t > 0.5,
                };
                let state = ReliefPose {
                    depth: t,
                    press: t,
                    hover: 1.,
                    ..Default::default()
                };
                let shape = Shape::new(mark, pose, false);
                for layer in layers(
                    ControlPalette::LIGHT,
                    Some(state),
                    matches!(mark, Play | Retry),
                ) {
                    let paths = shape.paths(origin + layer.offset);
                    assert!(
                        paths.iter().any(|(p, a)| p.is_some() && *a > 0.),
                        "{mark:?} at {t}"
                    );
                    for (path, alpha) in paths {
                        let Some(path) = path else { continue };
                        assert!((0.0..=1.).contains(&alpha));
                        for scale in [1., 1.25, 1.5, 2.] {
                            let painted = PaintedPath::new(path.clone(), scale, mask, layer.paint);
                            let b = painted.bounds();
                            assert!(painted.tile_count() > 0, "{mark:?} at {t}");
                            assert!(b.origin.x.0 >= 0. && b.origin.y.0 >= 0., "{mark:?} at {t}");
                            assert!(b.right().0 <= 30. * scale && b.bottom().0 <= 40. * scale);
                        }
                    }
                }
            }
        }
    }
}
